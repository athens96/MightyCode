//! C# `RunManager` (RunManager.cs): runs a pane's request — an agent CLI or a shell command — and turns what it says into the pane's
//! events. A run starts (`Begin`), its process is found, launched with its arguments and environment through the platform's
//! `ProcessHost`, read line by line (`ExecuteAsync`), steered (`TrySteer`), answered (permissions, plans, questions) and stopped
//! (`Stop`, 10 s). Its timers are C#'s: the graph published every second, a Claude run's input closed after 120 s of silence once
//! the request answered and no background task runs (`BackgroundIdleClose`), the permission handshake given 15 s (Claude's, and a
//! Codex `onRequest` run's app-server turn: `CodexApprovalChannel`, whose approvals are the pane's tool-permission requests).
//!
//! pi (`pi --mode rpc`) reads `get_state` and the prompt and keeps its stdin for a steer until its turn ended and it went quiet for
//! a second (`ClosePiWhenIdle`); its extensions' dialogs are the pane's question cards (`PiDialogChannel`), a deadline pi gives one
//! closing its card when it passes.
//!
//! An Antigravity run reads agy's stream through the parser, sends its card before the run's last status (`antigravityPermission`),
//! says a missing conversation once (`AntigravityStderr`) and follows the sub-agents' own transcripts about once a second, as a Codex
//! run's session files are, through the graph's [`GraphSink::read_children`] (C# `ReadChildren`).
//!
//! opencode and Hermes runs speak the Agent Client Protocol through [`AcpChannel`] (C# `StartAcp`, `EndAcp`, `StopHermes`): one
//! `opencode acp` / `hermes acp` per request, the pane's mode as OpenCode 2's rules (`OPENCODE_CONFIG_CONTENT`) or Hermes's edit
//! policy and `HERMES_YOLO_MODE`, the initialize given 45 s (Hermes 90 s), the server ended 2 s after the prompt's answer, Hermes told
//! `session/cancel` a second before a stop ends it. What Hermes's `state.db` says of a session to continue comes from the host
//! ([`HermesSessionReader`]: mighty-history reads it, which this crate cannot name).
//!
//! A sharing host's commands run in Windows PowerShell (`powershell_commands`, W8-D). The Agent IO / delegation binding (W7) plugs in through
//! [`RunBinding`]; the file originals (W4) through [`FileOriginals`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mighty_core::graph::GRAPH_PROVIDERS;
use mighty_core::model::{AgentActivity, LogEntry, Workspace};
use mighty_core::{time, wire};
use mighty_platform::process::{ChildReader, ChildWriter};
use mighty_platform::{BoxFuture, ChildControl};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot, watch};

use crate::acp::agents::{self, HermesStderrFilter, QuestionOutcome, QuestionTool};
use crate::acp::{self, AcpChannel, AcpHooks, AcpRequest};
use crate::activity;
use crate::antigravity::records as antigravity_records;
use crate::attachments::StagedAttachments;
use crate::codex_approval::{self, CodexApprovalChannel, CodexHooks};
use crate::computer_use::supports_computer_actions;
use crate::failure;
use crate::graph::{ChildSources, GraphFactory, GraphSink, GraphStart};
use crate::lines::{Lines, Next};
use crate::meta;
use crate::model::{RunEvent, StartRunRequest};
use crate::mods::{Connection, ModBridge, ModMetadata};
use crate::os;
use crate::parser::{ImageStore, OutputParser, ParserHooks, maximum_line_bytes};
use crate::permissions::{ChannelHooks, ClaudePermissionChannel, ProviderInput, ToolPermissionRequest};
use crate::phase_models;
use crate::pi_dialogs::{PiDialogChannel, PiDialogHooks};
use crate::plan_mode::{BackgroundTaskTracker, PlanDecision, TodoProgressTracker, work};
use crate::presentation::strings as copy;
use crate::providers::{self, ProviderCatalog};
use crate::questionnaire::UserQuestionAnswer;
use crate::repo_config::{self, Agent, CodexTrust, Found, LeaveOut, RepoAsk, RepoGate};
use crate::stream;
use crate::strings;
use crate::{Result, RunError, lock};

/// MC-38: the most a run's waiting requests (and what they name) take in what is left with the background daemon for a later app; the
/// daemon keeps at most 64 KiB of a process's meta.
const KEPT_REQUEST_BYTES: usize = 48 * 1024;

/// How long a run admitted right after the pane's last one waits for that one's task to end (its process tree, pumps and Mods connection;
/// as long as a stop waits for a run's end).
const PREVIOUS_WAIT: Duration = Duration::from_secs(10);

pub type Emit = Arc<dyn Fn(RunEvent) + Send + Sync>;
pub type PermissionSink = Arc<dyn Fn(ToolPermissionRequest) + Send + Sync>;
pub type ResolveWorkspace = Arc<dyn Fn(String) -> BoxFuture<'static, Result<Workspace>> + Send + Sync>;
pub type GraphNodes = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// What a pane's Agent IO and delegation binding (C# `AgentIOBinding`, W7) adds to a Claude or Codex run.
pub struct RunBinding {
    /// Laid over the CLI's own environment.
    pub environment: BTreeMap<String, String>,
    /// MC-401: the host's Unix listener for this run, independent of what the CLI and its commands inherit.
    pub agent_io_socket: Option<PathBuf>,
    pub arguments: Vec<String>,
    /// Every line the run logs or reads passes it (the pane's token never reaches the transcript).
    pub redact: Arc<dyn Fn(&str) -> String + Send + Sync>,
    /// Called once when the run's task ends, however it ends (W7's binding deletes the private MCP config file it wrote).
    pub ended: Option<Box<dyn FnOnce() + Send>>,
    /// MC-38: what the factory of a later app needs to bind this same run again, should this app let go of it while it runs (the
    /// background daemon keeps it): left in the daemon with the run ([`crate::model::KeptState`]'s `binding`), handed back to the
    /// factory in the adopted run's request.
    pub kept: Option<Value>,
}

pub type BindingFactory = Arc<dyn Fn(&StartRunRequest, &Workspace) -> Option<RunBinding> + Send + Sync>;

/// Where a Claude run's file originals are kept (C# `FileOriginalStore.Capture`, W4): the pane, the run's graph id, the folder the
/// run works in, and what an Edit, Write or MultiEdit result said (the parser's `FileOriginalHook` arguments).
pub type FileOriginals = Arc<dyn Fn(&str, &str, &str, &str, &str, &Value) + Send + Sync>;

/// Whether pi keeps the record of a session (C# `PiAgent.SessionFile(id, workspacePath, home, environment) is not null`, mighty-history's
/// `pi::session_file`): the session id, the folder the run works in and the CLI's environment.
pub type PiSessions = Arc<dyn Fn(&str, &str, &BTreeMap<String, String>) -> bool + Send + Sync>;
/// What Hermes's `state.db` says of a session before a run continues it (C# `HermesSessions.MessageCount` and `StartedWithFullAccess`
/// of `HermesSessions.StateDatabase(environment)`): given the run's CLI environment and the session id, its message count and whether it
/// started with `--yolo`, each None when it cannot be read (a pane that asks then starts a new session: `agents::hermes_resume`).
pub type HermesSessionReader = Arc<dyn Fn(&BTreeMap<String, String>, &str) -> (Option<i32>, Option<bool>) + Send + Sync>;
/// Shared memory lookup (`MC-13`) returning formatted `<shared-memory>` content for a workspace when configured.
pub type WorkspaceMemoryReader = Arc<dyn Fn(&Workspace) -> Option<String> + Send + Sync>;

/// `RunManager`'s constructor arguments and settable properties.
#[derive(Clone)]
pub struct RunManagerOptions {
    pub plugin_directory: String,
    pub resolve_workspace: ResolveWorkspace,
    pub emit: Emit,
    /// Set only by a host that can show the approval card: a Claude run then launches with host prompts over stdio.
    pub permission_requested: Option<PermissionSink>,
    pub images: Option<Arc<dyn ImageStore>>,
    pub graph: Option<Arc<dyn GraphFactory>>,
    /// Every graph node of a run as it changes (a sharing host's "graph" events); never after the run's last status.
    pub graph_nodes: Option<GraphNodes>,
    /// After the request's result, how long a silent CLI with no background task may keep stdin (C#: 120 s).
    pub background_idle_close: Duration,
    pub binding: Option<BindingFactory>,
    pub file_originals: Option<FileOriginals>,
    /// pi exits on a session it cannot find (one that never got an answer is not written): a run asked to continue a session this
    /// says pi has no record of starts a new one. None keeps every resume as asked.
    pub pi_sessions: Option<PiSessions>,
    /// agy's settings and the app's ledger the desktop service's Antigravity continuations hold rules in (C# `DesktopService.AntigravityRules`);
    /// the service takes them from here (the runner never reads them). None is the user's own settings without a ledger.
    pub antigravity_rules: Option<crate::antigravity::AntigravityRuleLeases>,
    /// The home an Antigravity run's sub-agents keep their transcripts under (`AntigravityRecords.Brain(home)`); None is the user's
    /// profile (C#'s `Environment.SpecialFolder.UserProfile`). Checks pass a fake one.
    pub antigravity_home: Option<PathBuf>,
    /// Hermes's session facts (None: nothing is read, as for a record that cannot be read: a pane that asks starts a new session, a
    /// full-access one continues it as asked).
    pub hermes_session: Option<HermesSessionReader>,
    /// A sharing host's command panes (C# `PowerShellCommands`, W8-D): on Windows each command runs as Windows PowerShell from this
    /// system folder, `-NoProfile -NonInteractive -Command <text>`, with `NoDefaultCurrentDirectoryInExePath=1` (C#
    /// `RemoteCommandShell.Launch`); None (and off Windows) the shell as for a local pane.
    pub powershell_commands: Option<String>,
    /// Optional shared memory lookup (`MC-13`) resolved per workspace when `StartRunRequest::memory_context` was not pre-populated.
    pub memory_for_workspace: Option<WorkspaceMemoryReader>,
    /// MC-140: the notes a bot kept, told to its new conversations (MC-184: with the person's USER.md). None: none are told.
    pub bot_notes: Option<crate::bot::BotNotesReader>,
    /// MC-186: the skills (`SKILL.md`) a bot's new conversation is told the list of, and a request's `@skill:<slug>` is given. None:
    /// no skill is told.
    pub bot_skills: Option<std::sync::Arc<dyn crate::bot::SkillSource>>,
    /// MC-370: the Mac host looks up its dedicated browser on each local agent launch, including after a new installation.
    pub chrome_for_testing: Option<fn() -> Option<PathBuf>>,
    /// MC-33: how an SSH workspace's folder is reached (the app's machine list). None: an SSH workspace's run is refused.
    pub ssh: Option<crate::ssh::SshResolver>,
    /// MC-34: the app's side of the OS sandbox (which runs are sandboxed, where refusals go, the reviewer). None: nothing is.
    pub sandbox: Option<Arc<dyn crate::sandbox::SandboxHost>>,
    /// MC-592: whether a person allowed what a folder makes an agent run by itself. None: nobody did, so every run leaves it out.
    pub repo_gate: Option<RepoGate>,
}

impl RunManagerOptions {
    pub fn new(plugin_directory: &str, resolve_workspace: ResolveWorkspace, emit: Emit) -> RunManagerOptions {
        RunManagerOptions {
            plugin_directory: plugin_directory.into(),
            resolve_workspace,
            emit,
            permission_requested: None,
            images: None,
            graph: None,
            graph_nodes: None,
            background_idle_close: Duration::from_secs(120),
            binding: None,
            file_originals: None,
            pi_sessions: None,
            antigravity_rules: None,
            antigravity_home: None,
            hermes_session: None,
            powershell_commands: None,
            memory_for_workspace: None,
            bot_notes: None,
            bot_skills: None,
            chrome_for_testing: None,
            ssh: None,
            sandbox: None,
            repo_gate: None,
        }
    }
}

/// C# `CancellationTokenSource` of one run.
struct Cancel(watch::Sender<bool>);

impl Cancel {
    fn new() -> Cancel {
        Cancel(watch::channel(false).0)
    }
    fn cancel(&self) {
        self.0.send_replace(true);
    }
    fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
    async fn cancelled(&self) {
        let mut receiver = self.0.subscribe();
        let _ = receiver.wait_for(|cancelled| *cancelled).await;
    }
}

/// A child's stdin as C# writes it (`Write`, `Flush`, `Close`), in order, from any thread: writes are queued to a task that owns
/// the pipe. A write after the close, or after the pipe broke, fails.
struct InputPipe {
    sender: Mutex<Option<mpsc::UnboundedSender<Input>>>,
    broken: Arc<AtomicBool>,
    /// MC-38: the app let go of the run (the background daemon keeps it): what the engine writes from now on is dropped, so its own
    /// teardown never reaches a run a later app takes up.
    held: AtomicBool,
}

/// What the pipe's task is handed: bytes, or a mark answered once everything before it was written.
enum Input {
    Bytes(Vec<u8>),
    Mark(oneshot::Sender<()>),
}

impl InputPipe {
    fn new(stdin: Option<ChildWriter>) -> InputPipe {
        let (sender, mut receiver) = mpsc::unbounded_channel::<Input>();
        let broken = Arc::new(AtomicBool::new(false));
        let flag = broken.clone();
        tokio::spawn(async move {
            let Some(mut stdin) = stdin else { return };
            while let Some(input) = receiver.recv().await {
                let bytes = match input {
                    Input::Bytes(bytes) => bytes,
                    Input::Mark(written) => {
                        let _ = written.send(());
                        continue;
                    }
                };
                if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                    flag.store(true, Ordering::SeqCst);
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });
        InputPipe { sender: Mutex::new(Some(sender)), broken, held: AtomicBool::new(false) }
    }

    fn write(&self, text: &str) -> std::io::Result<()> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        if self.held.load(Ordering::SeqCst) {
            return Ok(());
        }
        match lock(&self.sender).as_ref() {
            Some(sender) => sender.send(Input::Bytes(text.as_bytes().to_vec())).map_err(|_| std::io::ErrorKind::BrokenPipe.into()),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    /// `Input.Close()`: what was written still reaches the child, then its stdin ends.
    fn close(&self) {
        lock(&self.sender).take();
    }

    /// MC-38: nothing more is written, and what was written before has gone (within a second).
    async fn hold(&self) {
        self.held.store(true, Ordering::SeqCst);
        let (written, done) = oneshot::channel();
        let sent = lock(&self.sender).as_ref().is_some_and(|sender| sender.send(Input::Mark(written)).is_ok());
        if sent {
            let _ = tokio::time::timeout(Duration::from_secs(1), done).await;
        }
    }
}

type SharedSink = Arc<Mutex<Box<dyn GraphSink>>>;
type Redact = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// What `Run::redacted` puts in `MIGHTY_CLAUDE_BRIDGE_TOKEN`'s place.
const BRIDGE_TOKEN_REDACTED: &str = "<bridge-token-redacted>";

mod user_question;

/// One run (C# `RunManager.Run`).
struct Run {
    user_question: Mutex<Option<user_question::Card>>,
    request: StartRunRequest,
    cancel: Cancel,
    accepted: Mutex<Option<oneshot::Sender<std::result::Result<(), RunError>>>>,
    /// The process is up with its input open ([`Admitted::up`]).
    up: Arc<AtomicBool>,
    child: Mutex<Option<Arc<dyn ChildControl>>>,
    /// The CLI's process id once it started (0 before): the pane's ports are read from it and what it started (MC-26).
    child_pid: AtomicU32,
    input: Mutex<Option<Arc<InputPipe>>>,
    input_gate: Mutex<()>,
    permissions: Mutex<Option<Arc<ClaudePermissionChannel>>>,
    /// A Codex run in `onRequest`: the app-server channel its stdio carries.
    codex: Mutex<Option<Arc<CodexApprovalChannel>>>,
    /// A pi run's extension dialogs (its `ask_user` tool among them) as the pane's question card.
    pi_dialogs: Mutex<Option<Arc<PiDialogChannel>>>,
    /// pi's stdin was closed after its turn ended (or never opened): no steer follows.
    pi_input_closed: AtomicBool,
    /// An ACP agent's run (opencode, Hermes): the JSON-RPC channel its stdio carries.
    acp: Mutex<Option<Arc<AcpChannel>>>,
    /// The ACP prompt was answered and the runner ended the agent's server itself (not a failure).
    acp_ending: AtomicBool,
    /// stdin of an ACP run was closed after its prompt's answer.
    acp_input_closed: AtomicBool,
    parser: Mutex<Option<Arc<OutputParser>>>,
    tracker: Mutex<Option<SharedSink>>,
    redact: Mutex<Option<Redact>>,
    /// The binding's [`RunBinding::ended`], called when the run's task ends ([`RunEnd`]).
    binding_ended: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// MC-38: the binding's [`RunBinding::kept`] and the Mods bridge registration (id, token, URL), left in the background daemon
    /// for a later app should this one let go of the run ([`Exec::kept_state`]).
    kept_binding: Mutex<Option<Value>>,
    kept_bridge: Mutex<Option<Value>>,
    /// MC-34: the run's sandbox (its profile, proxy and network gate), closed when the run's task ends.
    sandbox: Mutex<Option<Arc<crate::sandbox::RunSandbox>>>,
    turn_reopened: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// The folder the run works in, once resolved.
    workspace_root: Mutex<Option<String>>,
    bytes: AtomicUsize,
    truncated: AtomicBool,
    activity_id: String,
    activity_bytes: AtomicUsize,
    finalizing: AtomicBool,
    /// MC-204: this run starts a new session in Code Mode, and the CLI the app found is known to have it: the pane is told once the
    /// CLI names the session ([`RunManager`]'s `code_mode_told`).
    code_mode_starting: AtomicBool,
    finished: AtomicBool,
    plan_cancelled: AtomicBool,
    /// A Claude process can outlive the user's request or accept a steer from another source.
    computer_expired: AtomicBool,
    turn_result_seen: AtomicBool,
    protocol_failed: AtomicBool,
    authentication_failure: AtomicBool,
    authentication_failure_text: Mutex<Option<String>>,
    /// MC-426: Claude Code stopped before going on with a conversation another sign-in began ([`failure::claude_account_switch`]).
    account_switch: AtomicBool,
    /// MC-604: not started, as the folder's hooks, servers and plugins were not allowed ([`Failure::NotAllowed`]).
    repo_refused: AtomicBool,
    /// MC-224: usage/quota limit signal captured during this run (distinct from authentication failure).
    usage_limit: Mutex<Option<failure::UsageLimit>>,
    usage_limit_text: Mutex<Option<String>>,
    rate_limit_rejected_reset: Mutex<Option<(Option<String>, Option<i64>)>>,
    cli_state: Mutex<Option<String>>,
    last_output: Mutex<Instant>,
    node_gate: Mutex<()>,
    done: watch::Sender<bool>,
    /// Antigravity cards the parser made and the stdout pump has not judged and sent yet (S-H1: their file rules are asked of the disk
    /// off the parser's thread, [`Exec::publish_antigravity_cards`]).
    antigravity_cards: Mutex<Vec<crate::antigravity::PermissionRequest>>,
    /// The pane's run this one was admitted after: its last status was out but its task still closing (its process tree, pumps, Mods
    /// connection). This run starts only once that one's end is told ([`Exec::run`]), so two runs of one pane never overlap, as C#'s
    /// never do; let go then.
    previous: Mutex<Option<Arc<Run>>>,
}

impl Run {
    fn redacted(&self, text: &str) -> String {
        match lock(&self.redact).as_ref() {
            Some(redact) => redact(text),
            None => text.to_string(),
        }
    }

    fn add_redactor(&self, next: Redact) {
        let mut slot = lock(&self.redact);
        *slot = Some(match slot.take() {
            Some(previous) => Arc::new(move |text: &str| next(&previous(text))),
            None => next,
        });
    }

    fn touch(&self) {
        *lock(&self.last_output) = Instant::now();
    }

    fn channel(&self) -> Option<Arc<ClaudePermissionChannel>> {
        lock(&self.permissions).clone()
    }

    fn codex(&self) -> Option<Arc<CodexApprovalChannel>> {
        lock(&self.codex).clone()
    }

    fn sandboxed(&self) -> Option<Arc<crate::sandbox::RunSandbox>> {
        lock(&self.sandbox).clone()
    }

    fn network_gate(&self) -> Option<Arc<crate::sandbox::gate::NetworkGate>> {
        self.sandboxed().and_then(|sandbox| sandbox.gate.clone())
    }

    fn pi_dialogs(&self) -> Option<Arc<PiDialogChannel>> {
        lock(&self.pi_dialogs).clone()
    }

    /// pi's stdin while it is open (C#'s writes under `InputGate`: never after the run's end or the close after its turn).
    fn pi_write(&self, text: &str) {
        let _gate = lock(&self.input_gate);
        if self.finished.load(Ordering::SeqCst) || self.pi_input_closed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(input) = lock(&self.input).as_ref() {
            let _ = input.write(text);
        }
    }

    fn acp(&self) -> Option<Arc<AcpChannel>> {
        lock(&self.acp).clone()
    }
}

struct Inner {
    options: RunManagerOptions,
    providers: Arc<ProviderCatalog>,
    runs: Mutex<HashMap<String, Arc<Run>>>,
    disposed: Mutex<bool>,
    bridge: ModBridge,
    /// MC-214: the panes told that their session is continued in Claude Code's Code Mode, as (pane, session): told once each.
    /// MC-204: a pane told that a session it started is in Code Mode has it here too, so the runs that continue it say nothing more.
    code_mode_told: Mutex<HashSet<(String, String)>>,
}

/// C# `RunManager`.
#[derive(Clone)]
pub struct RunManager {
    inner: Arc<Inner>,
}

/// A run [`RunManager::admit`] registered: what is left of its start (C# `run.Accepted`), awaited when the request waits for its
/// process.
#[must_use]
pub struct Admitted {
    accepted: Option<oneshot::Receiver<std::result::Result<(), RunError>>>,
    up: Arc<AtomicBool>,
}

impl Admitted {
    /// Set once the run's process is up with its input open, whether or not the request waits for that.
    pub(crate) fn up(&self) -> Arc<AtomicBool> {
        self.up.clone()
    }

    /// Returns once the run's process is up with its input open, or why it never got that far; at once when the request does not
    /// wait. A run whose task ended without saying (it panicked, or the runtime went away) did not start.
    pub async fn reached(self) -> Result<()> {
        match self.accepted {
            Some(accepted) => accepted.await.unwrap_or_else(|_| Err(RunError::State("The run ended before it started.".into()))),
            None => Ok(()),
        }
    }
}

/// UTF-16 chunks of at most `units`, a pair cut in two read as two U+FFFD as C#'s `Substring` and `Clean` make it.
fn utf16_chunks(text: &str, units: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut length = 0;
    for c in text.chars() {
        let width = c.len_utf16();
        if length + width > units {
            if width == 2 && length + 1 == units {
                current.push('\u{FFFD}');
                chunks.push(std::mem::take(&mut current));
                current.push('\u{FFFD}');
                length = 1;
                continue;
            }
            chunks.push(std::mem::take(&mut current));
            length = 0;
        }
        current.push(c);
        length += width;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// A pending action may not survive stop, completion or a new run on the same pane.
#[derive(Clone)]
pub struct ComputerTurn(std::sync::Weak<Run>);

impl ComputerTurn {
    pub fn live(&self) -> bool {
        self.0.upgrade().is_some_and(|run| {
            !run.computer_expired.load(Ordering::SeqCst)
                && !run.cancel.is_cancelled()
                && !run.finalizing.load(Ordering::SeqCst)
                && !run.finished.load(Ordering::SeqCst)
        })
    }

    pub fn same_turn(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }

    pub(crate) fn permits_call(&self, tool: &str, input: &Value) -> bool {
        self.live()
            && self.0.upgrade().is_some_and(|run| {
                interactive_computer_request(&run.request)
                    && run.request.local_computer_actions.as_ref().is_some_and(|chat| chat.permits_call(tool, input))
            })
    }

    pub fn same_chat(&self, pane: &mighty_core::model::RunSession, workspace: &Workspace) -> bool {
        self.0.upgrade().is_some_and(|run| {
            let request = &run.request;
            request.session_id == pane.id()
                && request.workspace_id == workspace.id()
                && request.provider == pane.provider()
                && pane.settings.as_ref().is_some_and(|s| request.settings().permission_mode == s.permission_mode)
                && request.local_computer_actions.as_ref().is_some_and(|chat| chat.matches(pane, workspace))
        })
    }

    // Keep the selected room/URL on the run, never on a receipt that can outlive it.
    pub fn permits(&self, action: &crate::computer_use::ComputerTarget) -> bool {
        self.live()
            && self.0.upgrade().is_some_and(|run| run.request.local_computer_actions.as_ref().is_some_and(|chat| chat.permits(action)))
    }
}

pub(crate) fn interactive_computer_request(request: &StartRunRequest) -> bool {
    request.local_computer_actions.is_some()
        && !request.adopted
        && request.handoff_prefix.is_none()
        && request.kind == "claude"
        && !request.unattended
        && request.permission_mode_override.is_none()
        && supports_computer_actions(&request.provider, &request.settings().permission_mode)
}

#[cfg(test)]
mod computer_turn_tests {
    use super::*;
    #[test]
    fn only_modes_with_mcp_tool_access_can_request_a_separate_approval() {
        for (provider, mode) in
            [("codex", "acceptEdits"), ("codex", "manual"), ("claude", "plan"), ("claude", "manual"), ("other", "fullAccess")]
        {
            assert!(!supports_computer_actions(provider, mode));
        }
        assert!(supports_computer_actions("codex", "onRequest"));
        assert!(supports_computer_actions("claude", "acceptEdits"));
    }
    #[test]
    fn remote_or_automatic_origins_cannot_inherit_a_local_permission_mode() {
        let mut run = StartRunRequest::new("p", "w", "claude", "read");
        run.settings = Some(mighty_core::model::RunSettings { permission_mode: "fullAccess".into(), ..Default::default() });
        assert!(!interactive_computer_request(&run));
        let pane =
            mighty_core::model::RunSession { workspace_id: Some("w".to_string()), settings: run.settings.clone(), ..Default::default() };
        run.local_computer_actions =
            crate::computer_use::LocalChat::capture(&pane, &Workspace { id: Some("w".to_string()), ..Default::default() }, None);
        assert!(interactive_computer_request(&run));
        for refused in [
            StartRunRequest { adopted: true, ..run.clone() },
            StartRunRequest { unattended: true, ..run.clone() },
            StartRunRequest { handoff_prefix: Some("handoff".into()), ..run.clone() },
            StartRunRequest { permission_mode_override: Some("plan".into()), ..run.clone() },
            run.clone().with_provider("gemini"),
            run.clone().with_settings(mighty_core::model::RunSettings { permission_mode: "manual".into(), ..Default::default() }),
        ] {
            assert!(!interactive_computer_request(&refused));
        }
    }
}

impl RunManager {
    pub fn computer_turn(&self, id: &str, workspace: &str, provider: &str) -> Option<ComputerTurn> {
        let run = self.run(id)?;
        let request = &run.request;
        let turn = ComputerTurn(Arc::downgrade(&run));
        // The previous MCP process can be finishing while a new run has just been admitted.
        // The new binding replaces it before kept_binding becomes available.
        (turn.live()
            && request.workspace_id == workspace
            && request.provider == provider
            && interactive_computer_request(request)
            && lock(&run.kept_binding).is_some())
        .then_some(turn)
    }
    pub fn new(providers: Arc<ProviderCatalog>, mut options: RunManagerOptions) -> RunManager {
        let inner = Arc::new_cyclic(|weak: &std::sync::Weak<Inner>| {
            // MC-34: a sandboxed run's requests also go to its reviewer (when it has one) while their cards wait.
            if options.sandbox.is_some()
                && let Some(sink) = options.permission_requested.clone()
            {
                let weak = weak.clone();
                options.permission_requested = Some(Arc::new(move |value: ToolPermissionRequest| {
                    let pending = value.state == "pending";
                    let reviewed = pending.then(|| value.clone());
                    sink(value);
                    if let (Some(value), Some(inner)) = (reviewed, weak.upgrade()) {
                        Self::review(&inner, value);
                    }
                }));
            }
            Inner {
                options,
                providers,
                runs: Mutex::new(HashMap::new()),
                disposed: Mutex::new(false),
                bridge: ModBridge::new(),
                code_mode_told: Mutex::new(HashSet::new()),
            }
        });
        RunManager { inner }
    }

    /// MC-140: the notes of the bot on `pane`, for its new conversation ([`RunManagerOptions::bot_notes`]).
    pub(crate) fn bot_notes(&self, pane: &str) -> crate::bot::BotMemory {
        self.inner.options.bot_notes.as_ref().map(|read| read(pane)).unwrap_or_default()
    }

    /// MC-186: where skills are read ([`RunManagerOptions::bot_skills`]).
    pub(crate) fn bot_skills(&self) -> Option<std::sync::Arc<dyn crate::bot::SkillSource>> {
        self.inner.options.bot_skills.clone()
    }

    /// MC-34: the reviewer's turn on one waiting request of a sandboxed run with the reviewer on: it may settle a safe one or deny;
    /// anything else (and a late or failed answer) stays the person's. Every decision is a line in the pane.
    fn review(inner: &Arc<Inner>, value: ToolPermissionRequest) {
        use crate::sandbox::{gate, reviewer};
        // A local computer request and its potentially private target stay with the human.
        if value.can_answer_questions
            || value.can_answer_plan
            || !value.can_allow
            || crate::computer_use::hosted_action(&value.tool_name, None).is_some()
        {
            return;
        }
        let Some(host) = inner.options.sandbox.clone() else { return };
        let Some(run) = lock(&inner.runs).get(&value.run_id).cloned() else { return };
        let Some(sandbox) = run.sandboxed().filter(|s| s.reviewer_on()) else { return };
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        let target = if value.tool_name == gate::NETWORK_TOOL { run.network_gate().and_then(|g| g.target_of(&value.id)) } else { None };
        let review = reviewer::Review {
            pane: value.run_id.clone(),
            provider: run.request.provider.clone(),
            folder: sandbox.folder.clone(),
            tool: value.tool_name.clone(),
            input_json: value.input_json.clone(),
            summary: value.summary.clone(),
            blocked_path: value.blocked_path.clone(),
            task: run.request.input.clone(),
            target,
        };
        let category = reviewer::category(&review);
        let answer = host.review(&sandbox.config, review);
        let manager = RunManager { inner: inner.clone() };
        handle.spawn(async move {
            let answer = match answer {
                Some(answer) => reviewer::within(answer, reviewer::TIME_LIMIT).await,
                None => Err(strings::get("sandbox.review.unavailable")),
            };
            let outcome = reviewer::decide(category, answer);
            let what = value.summary.clone();
            let (allow, reason) = match &outcome {
                reviewer::Outcome::Allow(reason) => (Some(true), reason),
                reviewer::Outcome::Deny(reason) => (Some(false), reason),
                reviewer::Outcome::Ask(reason) => (None, reason),
            };
            let reason = if reason == "timeout" { strings::get("sandbox.review.timedOut") } else { reason.clone() };
            if let Some(allow) = allow
                && manager.respond_to_tool_permission(&value.run_id, &value.id, allow).is_err()
            {
                // The person answered first: theirs stands.
                return;
            }
            let Some(run) = manager.run(&value.run_id) else { return };
            let words = [("what", what.as_str()), ("reason", reason.as_str())];
            let line = match allow {
                Some(true) => strings::get_with("sandbox.review.allowed", &words),
                Some(false) => strings::get_with("sandbox.review.denied", &words),
                None => strings::get_with("sandbox.review.asked", &words),
            };
            Exec::log(&run, &manager.inner.options.emit, "system", &line);
            if allow == Some(false) && value.tool_name != gate::NETWORK_TOOL {
                let block = crate::sandbox::Block { kind: "tool".into(), what, reason, at: time::now_o() };
                host.blocked(&value.run_id, &block);
            }
        });
    }

    /// MC-34: the connection a waiting network card of pane `session_id` asks about (its 항상 허용 saves it to the workspace's list).
    pub fn sandbox_target(&self, session_id: &str, request_id: &str) -> Option<crate::sandbox::hosts::Target> {
        self.run(session_id)?.network_gate()?.target_of(request_id)
    }

    pub fn providers(&self) -> Arc<ProviderCatalog> {
        self.inner.providers.clone()
    }

    pub fn is_running(&self, id: &str) -> bool {
        lock(&self.inner.runs).contains_key(id)
    }

    /// A closed pane's Code Mode notices go with it (MC-204).
    pub fn forget_pane(&self, id: &str) {
        lock(&self.inner.code_mode_told).retain(|(pane, _)| pane != id);
    }

    /// The process id of the CLI running for pane `id` (MC-26: its ports); None while none runs or it has not started.
    pub fn process_id(&self, id: &str) -> Option<u32> {
        lock(&self.inner.runs).get(id).map(|run| run.child_pid.load(Ordering::SeqCst)).filter(|&pid| pid > 0)
    }

    /// `StartAsync`: the run begins; a request with attachments returns once its process is up (or why it never got there).
    pub async fn start(&self, request: StartRunRequest) -> Result<()> {
        self.begin(request, false).await
    }

    /// `StartReachedAsync`: returns once the run's process is up with its input open, or why it never got that far.
    pub async fn start_reached(&self, request: StartRunRequest) -> Result<()> {
        self.begin(request, true).await
    }

    async fn begin(&self, value: StartRunRequest, awaited: bool) -> Result<()> {
        self.admit(value, awaited)?.reached().await
    }

    /// `Begin`'s synchronous part, as C#'s `StartAsync` runs it before its first await: the request checked, the run registered
    /// (a stop finds it from now on) and its task started. The [`Admitted`] waits for the process when the request asks for that.
    pub fn admit(&self, value: StartRunRequest, awaited: bool) -> Result<Admitted> {
        let request = value.validate()?;
        if request.provider == "codex"
            && request.settings().permission_mode == "onRequest"
            && self.inner.options.permission_requested.is_none()
        {
            return Err(RunError::State("Codex approval requests require a local approval surface.".into()));
        }
        let receiver;
        let up = Arc::new(AtomicBool::new(false));
        {
            let disposed = lock(&self.inner.disposed);
            if *disposed {
                return Err(RunError::State("the run manager is closed".into()));
            }
            let mut runs = lock(&self.inner.runs);
            if runs.len() >= 16 {
                return Err(RunError::State(strings::get("run.error.tooManyConcurrent")));
            }
            // A run whose last status is out is over for everyone outside its task: the service ended its route and told delegation on
            // that status, while the task still closes (its RunEnd takes it off the list a moment later). A send in that moment
            // (delegation's next item for the pane, a phone's send) is admitted instead of refused, but its run starts only once the
            // older one's end is told (`previous`); the older run's end leaves this newer entry in place (RunEnd removes only its own).
            let previous = runs.get(&request.session_id).cloned();
            if previous.as_ref().is_some_and(|run| !run.finished.load(Ordering::SeqCst)) {
                return Err(RunError::State(strings::get("run.error.alreadyRunning")));
            }
            let waits = awaited || request.attachment_list().is_some();
            let (sender, accepted) = oneshot::channel();
            receiver = waits.then_some(accepted);
            let run = Arc::new(Run {
                request: request.clone(),
                cancel: Cancel::new(),
                accepted: Mutex::new(waits.then_some(sender)),
                up: up.clone(),
                child: Mutex::new(None),
                child_pid: AtomicU32::new(0),
                input: Mutex::new(None),
                input_gate: Mutex::new(()),
                permissions: Mutex::new(None),
                codex: Mutex::new(None),
                user_question: Mutex::new(None),
                pi_dialogs: Mutex::new(None),
                pi_input_closed: AtomicBool::new(false),
                acp: Mutex::new(None),
                acp_ending: AtomicBool::new(false),
                acp_input_closed: AtomicBool::new(false),
                parser: Mutex::new(None),
                tracker: Mutex::new(None),
                redact: Mutex::new(None),
                binding_ended: Mutex::new(None),
                kept_binding: Mutex::new(None),
                kept_bridge: Mutex::new(None),
                sandbox: Mutex::new(None),
                turn_reopened: Mutex::new(None),
                workspace_root: Mutex::new(None),
                bytes: AtomicUsize::new(0),
                truncated: AtomicBool::new(false),
                activity_id: wire::new_id(),
                activity_bytes: AtomicUsize::new(0),
                finalizing: AtomicBool::new(false),
                code_mode_starting: AtomicBool::new(false),
                finished: AtomicBool::new(false),
                plan_cancelled: AtomicBool::new(false),
                computer_expired: AtomicBool::new(false),
                turn_result_seen: AtomicBool::new(false),
                protocol_failed: AtomicBool::new(false),
                authentication_failure: AtomicBool::new(false),
                authentication_failure_text: Mutex::new(None),
                account_switch: AtomicBool::new(false),
                repo_refused: AtomicBool::new(false),
                usage_limit: Mutex::new(None),
                usage_limit_text: Mutex::new(None),
                rate_limit_rejected_reset: Mutex::new(None),
                cli_state: Mutex::new(None),
                last_output: Mutex::new(Instant::now()),
                node_gate: Mutex::new(()),
                done: watch::channel(false).0,
                antigravity_cards: Mutex::new(vec![]),
                previous: Mutex::new(previous),
            });
            runs.insert(request.session_id.clone(), run.clone());
            let inner = self.inner.clone();
            tokio::spawn(async move {
                Exec::run(inner, run).await;
            });
        }
        Ok(Admitted { accepted: receiver, up })
    }

    fn run(&self, id: &str) -> Option<Arc<Run>> {
        lock(&self.inner.runs).get(id).cloned()
    }

    /// `RespondToToolPermission`: 이번만 허용 / 거부 for one waiting request of one run. Once a stop has begun no answer goes (as
    /// `AnswerQuestionnaire`): an Allow pressed in Hermes's second between its `session/cancel` and its end never reaches it.
    pub fn respond_to_tool_permission(&self, session_id: &str, request_id: &str, allow: bool) -> Result<()> {
        let Some(run) = self.run(session_id).filter(|run| !run.cancel.is_cancelled()) else {
            return Err(RunError::State(copy::already_settled()));
        };
        if self.answer_local_question(&run, request_id, allow, None)? {
            return Ok(());
        }
        // MC-34: the sandbox's network card.
        if let Some(gate) = run.network_gate().filter(|gate| gate.owns(request_id)) {
            return gate.respond(request_id, allow).map_err(RunError::State);
        }
        if let Some(codex) = run.codex() {
            return codex.respond(request_id, allow);
        }
        if let Some(acp) = run.acp() {
            return acp.respond(request_id, allow);
        }
        if let Some(dialogs) = run.pi_dialogs() {
            return dialogs.respond(request_id, allow);
        }
        match run.channel() {
            Some(channel) => channel.respond(request_id, allow),
            None => Err(RunError::State(copy::already_settled())),
        }
    }

    /// `TrySteerAsync`: a follow-up joins a running Claude turn's open stdin (after the request's result it opens a new turn); pi takes
    /// it as a `steer` command while its turn is open (read after the current tool calls, before the next model call).
    pub fn try_steer(&self, session_id: &str, text: &str) -> bool {
        let Some(run) = self.run(session_id) else { return false };
        if run.request.provider == "pi" {
            let _gate = lock(&run.input_gate);
            let open = lock(&run.parser).as_ref().is_some_and(|parser| parser.pi_turn_open());
            if run.finalizing.load(Ordering::SeqCst)
                || run.finished.load(Ordering::SeqCst)
                || run.cancel.is_cancelled()
                || run.pi_input_closed.load(Ordering::SeqCst)
                || !open
                || lock(&run.child).is_none()
            {
                return false;
            }
            let written = lock(&run.input).as_ref().is_some_and(|input| input.write(&ProviderInput::pi_steer(text)).is_ok());
            if written {
                run.touch();
            }
            return written;
        }
        if run.finalizing.load(Ordering::SeqCst)
            || run.finished.load(Ordering::SeqCst)
            || run.cancel.is_cancelled()
            || run.request.provider != "claude"
        {
            return false;
        }
        let Some(channel) = run.channel() else { return false };
        // The steer opens a new turn: the last turn's result no longer lets the input close, and what the CLI last said of its
        // session is not what it does now. Reset under the channel's lock, right after the write: the steered turn's own result
        // can only be read after it, so it is never lost behind the reset. (C# RunManager.cs TrySteer resets neither.)
        // Revoke *before* the write. An MCP request can race the stdout reader on another socket.
        let accepted = channel.steer_guarded(
            text,
            || run.computer_expired.store(true, Ordering::SeqCst),
            || {
                run.turn_result_seen.store(false, Ordering::SeqCst);
                *lock(&run.cli_state) = None;
            },
        );
        if accepted {
            run.touch();
            let reopened = lock(&run.turn_reopened).clone();
            if let Some(reopened) = reopened {
                reopened();
            }
            let tracker = lock(&run.tracker).clone();
            if let Some(tracker) = tracker {
                lock(&tracker).steer(&wire::new_id(), text);
            }
        }
        accepted
    }

    /// `AnswerPlan`: one pending ExitPlanMode request answered. A cancel is marked first, so an exit racing it still ends stopped.
    pub fn answer_plan(&self, session_id: &str, request_id: &str, decision: &PlanDecision) -> Result<mighty_core::model::PlanRecord> {
        let settled = || RunError::State(strings::get("plan.error.settled"));
        let run = self.run(session_id).ok_or_else(settled)?;
        if run.finalizing.load(Ordering::SeqCst)
            || run.finished.load(Ordering::SeqCst)
            || run.cancel.is_cancelled()
            || run.request.provider != "claude"
        {
            return Err(settled());
        }
        let channel = run.channel().ok_or_else(settled)?;
        let cancelling = decision.kind == "cancel";
        let parser = lock(&run.parser).clone();
        if cancelling {
            run.plan_cancelled.store(true, Ordering::SeqCst);
            if let Some(parser) = &parser {
                parser.suppress_interrupted_result.store(true, Ordering::SeqCst);
            }
        }
        let answer = channel.answer_plan(request_id, decision);
        if answer.is_err() && cancelling {
            run.plan_cancelled.store(false, Ordering::SeqCst);
            if let Some(parser) = &parser {
                parser.suppress_interrupted_result.store(false, Ordering::SeqCst);
            }
        }
        answer
    }

    /// `AnswerQuestionnaire`: Claude's AskUserQuestion, an ACP agent's form or clarify (opencode, Hermes), or a pi extension's dialog,
    /// answered.
    pub fn answer_questionnaire(
        &self,
        session_id: &str,
        request_id: &str,
        answers: &indexmap::IndexMap<String, UserQuestionAnswer>,
    ) -> Result<()> {
        let gone = || RunError::State(copy::already_settled());
        let run = self.run(session_id).ok_or_else(gone)?;
        if run.finalizing.load(Ordering::SeqCst) || run.finished.load(Ordering::SeqCst) || run.cancel.is_cancelled() {
            return Err(gone());
        }
        if self.answer_local_question(&run, request_id, false, Some(answers))? {
            return Ok(());
        }
        if let Some(codex) = run.codex() {
            return codex.answer_questions(request_id, answers);
        }
        if let Some(acp) = run.acp() {
            return acp.answer_questions(request_id, answers);
        }
        if let Some(dialogs) = run.pi_dialogs() {
            return dialogs.answer_questions(request_id, answers);
        }
        if run.request.provider != "claude" {
            return Err(gone());
        }
        run.channel().ok_or_else(gone)?.answer_questions(request_id, answers)
    }

    /// `StopAsync`: the run is cancelled and its process ended; waits up to 10 s for its end.
    pub async fn stop(&self, session_id: &str) -> Result<()> {
        if !wire::identifier(session_id) {
            return Err(RunError::Invalid(strings::get("run.error.invalidId")));
        }
        let Some(run) = self.run(session_id) else { return Ok(()) };
        run.cancel.cancel();
        // Hermes's turn runs in its gateway: session/cancel goes first and the process ends a second later (C#'s token registration,
        // StopHermes). Ending it here as well would close its stdin before Hermes read the cancel.
        if run.request.provider == "hermes" {
            Exec::stop_hermes(&run);
        } else if let Some(child) = lock(&run.child).clone() {
            child.kill();
        }
        let mut done = run.done.subscribe();
        if tokio::time::timeout(Duration::from_secs(10), done.wait_for(|d| *d)).await.is_err() {
            if let Some(child) = lock(&run.child).clone() {
                child.kill();
            }
            return Err(RunError::TimedOut(strings::get("run.error.stopTimeout")));
        }
        Ok(())
    }

    /// `DisposeAsync`: every run stopped, the Mods bridge closed.
    pub async fn dispose(&self) {
        let (active, previous): (Vec<String>, Vec<Arc<Run>>) = {
            *lock(&self.inner.disposed) = true;
            let runs = lock(&self.inner.runs);
            (runs.keys().cloned().collect(), runs.values().filter_map(|run| lock(&run.previous).clone()).collect())
        };
        for id in active {
            let _ = self.stop(&id).await;
        }
        // A run replaced while its task still closed is off the list: its end is awaited too (bounded, as a stop's).
        for run in previous {
            let mut done = run.done.subscribe();
            let _ = tokio::time::timeout(PREVIOUS_WAIT, done.wait_for(|done| *done)).await;
        }
        self.inner.bridge.dispose().await;
    }
}

/// What a run's end owes whatever happened to its task (the last steps of C#'s `finally`): a child the task never closed ended, the
/// run off the list, its start answered (Ok unless it failed), and a stop waiting for it told. Dropped when the run's task ends, or
/// while it unwinds.
struct RunEnd {
    inner: Arc<Inner>,
    run: Arc<Run>,
    start_failure: Option<RunError>,
}

impl Drop for RunEnd {
    fn drop(&mut self) {
        let run = &self.run;
        if let Some(child) = lock(&run.child).take() {
            child.kill();
        }
        if let Some(ended) = lock(&run.binding_ended).take() {
            ended();
        }
        if let Some(sandbox) = lock(&run.sandbox).take() {
            sandbox.close();
        }
        {
            let mut runs = lock(&self.inner.runs);
            if runs.get(&run.request.session_id).is_some_and(|current| Arc::ptr_eq(current, run)) {
                runs.remove(&run.request.session_id);
            }
        }
        if let Some(sender) = lock(&run.accepted).take() {
            let _ = sender.send(match self.start_failure.take() {
                Some(error) => Err(error),
                None => Ok(()),
            });
        }
        run.done.send_replace(true);
    }
}

/// What one run's task works with (the closures of C#'s `ExecuteAsync`).
struct Exec {
    inner: Arc<Inner>,
    run: Arc<Run>,
    parser: Arc<OutputParser>,
    tracker: Option<SharedSink>,
    graph_dirty: Arc<AtomicBool>,
    graph_gate: Mutex<()>,
    graph_stop: Cancel,
    todos: Mutex<TodoProgressTracker>,
    background: Mutex<BackgroundTaskTracker>,
    plan_gate: Mutex<()>,
    todo_run_id: Option<String>,
    /// Where `ReadChildren` finds the run's sub-agents (set once the run is under way), and whether reading them failed.
    children: Mutex<Children>,
    hermes_saves: HermesSaves,
    emit: Emit,
}

/// The Hermes pickers being written ([`Exec::save_hermes_models`]): numbered as asked for, the newest written last, each awaited at the
/// run's end.
#[derive(Default)]
struct HermesSaves {
    next: std::sync::atomic::AtomicU64,
    written: Arc<Mutex<u64>>,
    pending: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

/// C#'s `codexHome` (here the CLI's environment the run started with, which says where Codex keeps it), `antigravityBrain` and
/// `watcherDisabled`; `closed` once the closing read began (nothing is read after it).
#[derive(Default)]
struct Children {
    environment: Option<BTreeMap<String, String>>,
    antigravity_brain: Option<PathBuf>,
    disabled: bool,
    closed: bool,
}

enum Failure {
    Cancelled,
    Error(String),
    /// MC-604: the person chose not to run it: no crash.
    Declined(String),
    /// MC-604: what the folder holds was not allowed, and the agent cannot run without it.
    NotAllowed(String),
}

impl From<RunError> for Failure {
    fn from(error: RunError) -> Failure {
        match error {
            RunError::Cancelled(_) => Failure::Cancelled,
            other => Failure::Error(other.message().to_string()),
        }
    }
}

/// Where a run's own hooks and servers are looked for ([`Exec::repo_gate`]).
struct RepoPlace<'a> {
    agent: Agent,
    folder: &'a str,
    /// This computer's; an SSH machine says its own.
    own: repo_config::Own,
    ssh: Option<&'a crate::ssh::SshLaunch>,
    environment: &'a BTreeMap<String, String>,
}

/// What [`Exec::repo_gate`] decided.
#[derive(Default)]
struct RepoGated {
    leave_out: Option<LeaveOut>,
    /// What Codex is told of the folder; None when it is left to itself, or its paths are not known.
    trust: Option<CodexTrust>,
    /// What the folder held when the run was allowed to use it.
    seen: Option<Found>,
}

/// MC-599: Codex drops a folder's `AGENTS.md` with the rest: the prompt says where it is.
fn left_out_instructions(request: &StartRunRequest) -> Option<String> {
    let out = request.leave_out.as_ref().filter(|_| request.provider == "codex" && !request.input.starts_with('/'))?;
    repo_config::others::read_instructions(&out.instructions)
}

impl Exec {
    /// `RunManager.Log`: one transcript line of the run (an answer whole, anything else in pieces of 8192), output bounded to 2 MiB.
    fn log(run: &Run, emit: &Emit, kind: &str, text: &str) {
        Exec::phased_log(run, emit, kind, text, None);
    }

    /// [`Exec::log`] with an answer's phase (MC-326), kept on its entry.
    fn phased_log(run: &Run, emit: &Emit, kind: &str, text: &str, phase: Option<mighty_core::model::MessagePhase>) {
        if run.finished.load(Ordering::SeqCst) || text.is_empty() {
            return;
        }
        let text = run.redacted(text);
        let provider = run.request.provider.as_str();
        if kind == "error" && provider == "claude" && failure::claude_account_switch_text(&text) {
            run.account_switch.store(true, Ordering::SeqCst);
        }
        if kind == "error" && provider == "gemini" {
            run.authentication_failure.store(failure::antigravity(&text), Ordering::SeqCst);
        } else if kind == "error" && failure::matches(provider, &text) {
            run.authentication_failure.store(true, Ordering::SeqCst);
        }
        if kind == "error"
            && let Some(limit) = failure::usage_limit_text(provider, &text)
        {
            *lock(&run.usage_limit) = Some(limit);
        }
        if matches!(kind, "output" | "assistant") {
            if run.truncated.load(Ordering::SeqCst) {
                return;
            }
            if run.bytes.fetch_add(text.len(), Ordering::SeqCst) + text.len() > 2 * 1024 * 1024 {
                run.truncated.store(true, Ordering::SeqCst);
                emit(RunEvent::log(&run.request.session_id, "system", &strings::get("run.error.outputTruncated"), Some(provider)));
                return;
            }
        }
        if kind == "assistant" {
            let mut event = RunEvent::log(&run.request.session_id, kind, &text, Some(provider));
            if let Some(entry) = &mut event.entry {
                entry.phase = phase;
            }
            emit(event);
            return;
        }
        let named = if run.request.kind == "shell" { None } else { Some(provider) };
        for chunk in utf16_chunks(&text, 8192) {
            emit(RunEvent::log(&run.request.session_id, kind, &chunk, named));
        }
    }

    /// `RunManager.Activity`: a tool row (as a transcript line too) or the turn's state; outputs bounded to 2 MiB a run.
    fn activity(run: &Run, emit: &Emit, value: &AgentActivity) {
        if run.finished.load(Ordering::SeqCst) {
            return;
        }
        let Some(mut value) = activity::normalized(value, false) else { return };
        if let Some(output) = &value.output
            && run.activity_bytes.fetch_add(output.len(), Ordering::SeqCst) + output.len() > 2 * 1024 * 1024
        {
            value.output = None;
        }
        if value.kind != "turn" {
            let mut entry = LogEntry::new(value.id.clone(), "system", value.summary.clone(), time::now_o(), Some(value.provider.clone()));
            entry.activity = Some(value.clone());
            emit(RunEvent::entry(&run.request.session_id, entry));
        }
        emit(RunEvent { activity: Some(value), ..RunEvent::new(&run.request.session_id, "activity") });
    }

    /// The channel failed closed, or a write to the CLI failed: the run ends in an error, said once, and its process is ended.
    fn fail_protocol(run: &Run, emit: &Emit, message: &str) {
        if !run.protocol_failed.swap(true, Ordering::SeqCst) {
            Self::log(run, emit, "error", message);
        }
        run.cancel.cancel();
        if let Some(child) = lock(&run.child).clone() {
            child.kill();
        }
    }

    /// `StopHermes`: Hermes's turn runs in its gateway — `session/cancel` goes first, and the process ends a second later
    /// (M/ProcessRunner.swift cancelGrace). Without a turn in flight the process ends at once. Before the cancel every approval still
    /// waiting is answered `cancelled`, as ACP's prompt turn says the client must ([`AcpChannel::cancel_permissions`]).
    fn stop_hermes(run: &Arc<Run>) {
        let control = lock(&run.child).clone();
        let acp = run.acp();
        let frame = acp.as_ref().and_then(|acp| acp.cancellation.take());
        let Some(frame) = frame else {
            if let Some(control) = control {
                control.kill();
            }
            return;
        };
        if let Some(acp) = &acp {
            acp.cancel_permissions();
        }
        {
            let _gate = lock(&run.input_gate);
            if !run.acp_input_closed.load(Ordering::SeqCst)
                && let Some(input) = lock(&run.input).as_ref()
            {
                let _ = input.write(&frame);
            }
        }
        if let Some(control) = control {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                control.kill();
            });
        }
    }

    /// `EndAcp`: the ACP prompt was answered (or failed) — stdin closes, and an agent server still up two seconds later is ended by the
    /// runner, which does not fail the run.
    fn end_acp(run: &Arc<Run>, pipe: &Arc<InputPipe>, control: &Arc<dyn ChildControl>) {
        {
            let _gate = lock(&run.input_gate);
            if run.finished.load(Ordering::SeqCst) || run.acp_input_closed.swap(true, Ordering::SeqCst) {
                return;
            }
            pipe.close();
        }
        let (run, control) = (run.clone(), control.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let exited = tokio::time::timeout(Duration::ZERO, control.wait()).await.is_ok();
            if run.finished.load(Ordering::SeqCst) || exited {
                return;
            }
            run.acp_ending.store(true, Ordering::SeqCst);
            control.kill();
        });
    }

    /// The ACP channel failed closed: the run ends in an error that says why, and its process is ended (Hermes's after its cancel).
    fn acp_failed(run: &Arc<Run>, emit: &Emit, message: &str) {
        run.protocol_failed.store(true, Ordering::SeqCst);
        Self::log(run, emit, "error", message);
        if run.request.provider == "hermes" {
            Self::stop_hermes(run);
        } else if let Some(control) = lock(&run.child).clone() {
            control.kill();
        }
    }

    /// `StartAcp`: the ACP channel of an opencode or Hermes run (M/MightyCore/ProcessRunner.swift) — its prompt (the request, the
    /// attachments' copies and pictures, Hermes's clarify note), its settings, the notices the run starts with, Hermes's admission (no
    /// provider, no session) and picker, and where its frames, events, cards and end go.
    fn start_acp(
        self: &Arc<Self>,
        launch: &StartRunRequest,
        workspace_path: &str,
        staged: Option<&StagedAttachments>,
        questions: &QuestionTool,
        pipe: &Arc<InputPipe>,
        control: &Arc<dyn ChildControl>,
    ) -> Arc<AcpChannel> {
        let run = self.run.clone();
        let request = &run.request;
        let hermes = request.provider == "hermes";
        let models = if hermes { self.inner.providers.hermes_model_cache() } else { None };
        match questions.first {
            Some(QuestionOutcome::Enabled) => {
                let value = questions.list.clone().unwrap_or_default().join(", ");
                let notice =
                    strings::get_with("run.notice.hermesClarifyEnabled", &[("key", agents::HERMES_QUESTION_KEY), ("value", &value)]);
                Self::log(&run, &self.emit, "system", &notice);
            }
            Some(QuestionOutcome::Missing) => {
                let notice = strings::get_with("run.notice.hermesClarifyMissing", &[("key", agents::HERMES_QUESTION_KEY)]);
                Self::log(&run, &self.emit, "system", &notice);
            }
            _ => {}
        }
        let files = staged.map(|s| s.files.as_slice()).unwrap_or(&[]);
        let picture = |media_type: &str| media_type.starts_with("image/");
        // Each copy by its plain path (a staged path never holds a quote), as Antigravity and pi read theirs.
        let references: Vec<String> = files
            .iter()
            .filter(|(attachment, _)| !picture(&attachment.media_type))
            .map(|(attachment, path)| {
                format!(
                    "Attached file {}: \"{}\" (read this copy as needed).",
                    mighty_core::json::escape(&attachment.name),
                    path.to_string_lossy()
                )
            })
            .collect();
        // Hermes's clarify note, checklist words, and shared memory follow the request in the prompt alone (the transcript keeps the request).
        let mut notes: Vec<String> = Vec::new();
        if hermes && questions.asks {
            notes.push(agents::HERMES_PROMPT_NOTE.into());
        }
        if let Some(instr) = crate::checklist::instruction(&request.provider).filter(|_| crate::checklist::wanted(request)) {
            notes.push(instr.into());
        }
        if let Some(mem) = crate::model::memory_block(request.memory_context.as_deref()) {
            notes.push(mem);
        }
        let note = (!notes.is_empty()).then(|| notes.join("\n\n"));
        let prompt = acp::prompt_text(&request.input, &references, note.as_deref());
        let images = files
            .iter()
            .filter(|(attachment, _)| picture(&attachment.media_type))
            .map(|(attachment, _)| (attachment.media_type.clone(), attachment.data_base64.clone()))
            .collect();
        let config_values = if hermes { agents::hermes_config_values(launch) } else { agents::opencode_config_values(launch) };
        let (write_run, write_pipe) = (run.clone(), pipe.clone());
        let (consume_exec, consume_models) = (self.clone(), models.clone());
        let (emit_run, permission) = (run.clone(), self.inner.options.permission_requested.clone());
        let parser = self.parser.clone();
        let (warning_run, warning_emit) = (run.clone(), self.emit.clone());
        let (fail_run, fail_emit) = (run.clone(), self.emit.clone());
        let (end_run, end_pipe, end_control) = (run.clone(), pipe.clone(), control.clone());
        let hooks = AcpHooks {
            write: Arc::new(move |text| {
                let _gate = lock(&write_run.input_gate);
                if write_run.finished.load(Ordering::SeqCst) || write_run.acp_input_closed.load(Ordering::SeqCst) {
                    return;
                }
                let _ = write_pipe.write(text);
            }),
            consume: Arc::new(move |line| {
                if consume_exec.run.finished.load(Ordering::SeqCst) {
                    return;
                }
                // The picker a Hermes session offers is the model menu's list from then on.
                if let Some(models) = &consume_models
                    && let Ok(value) = serde_json::from_str::<Value>(line)
                {
                    match value.get("type").and_then(Value::as_str) {
                        Some("acp.session") => consume_exec.save_hermes_models(value.get("configOptions"), models),
                        Some("acp.update")
                            if value.get("update").and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str)
                                == Some("config_option_update") =>
                        {
                            consume_exec.save_hermes_models(value["update"].get("configOptions"), models);
                        }
                        _ => {}
                    }
                }
                consume_exec.consume(line);
            }),
            // Under the node gate, which the run's last status is sent under too: a card is handed over before that status or not at all.
            // (The channel delivers one callback at a time, so a sink answering at once never comes back in here while it is held.)
            emit: Arc::new(move |value| {
                let _gate = lock(&emit_run.node_gate);
                if !emit_run.finished.load(Ordering::SeqCst)
                    && let Some(sink) = &permission
                {
                    sink(value);
                }
            }),
            activity: Arc::new(move |value, state| parser.permission_activity(value, state)),
            warning: Arc::new(move |message| Exec::log(&warning_run, &warning_emit, "system", message)),
            fail: Arc::new(move |message| Exec::acp_failed(&fail_run, &fail_emit, message)),
            completed: Arc::new(move || Exec::end_acp(&end_run, &end_pipe, &end_control)),
            // Hermes without a provider would open a session that can never answer: the run stops as a missing sign-in.
            admit: hermes.then(|| {
                let models = models.clone();
                Arc::new(move |result: &Value| {
                    if agents::hermes_provider(result).is_some() {
                        return None;
                    }
                    agents::hermes_forget_models(models.as_deref());
                    Some(strings::get("run.error.hermesNoProvider"))
                }) as acp::AdmitHook
            }),
        };
        Arc::new(AcpChannel::new(
            AcpRequest {
                run_id: request.session_id.clone(),
                resume_id: launch.resume_id.clone(),
                workspace_path: workspace_path.to_string(),
                prompt_text: prompt,
                images,
                config_values,
                free_choices: hermes,
            },
            hooks,
        ))
    }

    /// `HermesAgent.SaveModels` off the run's own threads (a file read and write, asked for from the stdout pump): when two overlap the
    /// newer picker is the one kept, and the run's end waits for every save ([`Exec::saved_hermes_models`]), so the menu read after a
    /// Hermes run has it.
    fn save_hermes_models(&self, options: Option<&Value>, path: &Path) {
        let Some(options) = options.cloned() else { return };
        let saves = &self.hermes_saves;
        let number = saves.next.fetch_add(1, Ordering::SeqCst) + 1;
        let (written, path) = (saves.written.clone(), path.to_path_buf());
        let save = std::thread::spawn(move || {
            let mut last = lock(&written);
            if *last < number {
                *last = number;
                agents::hermes_save_models(Some(&options), Some(&path));
            }
        });
        lock(&saves.pending).push(save);
    }

    /// Waits for every Hermes picker save begun so far (on a blocking thread).
    fn saved_hermes_models(&self) {
        let pending = std::mem::take(&mut *lock(&self.hermes_saves.pending));
        for save in pending {
            let _ = save.join();
        }
    }

    /// `HandOver`: one graph node to the host, unless the run's last status is already out.
    fn hand_over(inner: &Inner, run: &Run, node: Value) {
        let _gate = lock(&run.node_gate);
        if run.finished.load(Ordering::SeqCst) {
            return;
        }
        if let Some(nodes) = &inner.options.graph_nodes {
            // A host callback that fails loses its node, never the run's last status (C#'s catch around it).
            let id = &run.request.session_id;
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| nodes(id, node)));
        }
    }

    /// The run's task: its body in a task of its own, so a panic in it is caught there; whatever happened, [`RunEnd`] then takes the
    /// run off the list, answers its start and tells a waiting stop.
    async fn run(inner: Arc<Inner>, run: Arc<Run>) {
        let mut end = RunEnd { inner: inner.clone(), run: run.clone(), start_failure: None };
        // Admitted right after the pane's last run's status: nothing of this one starts before that one's task has ended (bounded; a
        // stop meanwhile is the body's first cancel check).
        Self::after_previous(&run).await;
        match tokio::spawn(Self::run_body(inner.clone(), run.clone())).await {
            Ok(start_failure) => end.start_failure = start_failure,
            Err(failed) => {
                let text = match failed.try_into_panic() {
                    Ok(payload) => payload
                        .downcast_ref::<&str>()
                        .map(|text| text.to_string())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "The run failed.".into()),
                    Err(_) => "The run was cancelled.".into(),
                };
                Self::panicked(&inner, &run, &text).await;
                end.start_failure = Some(RunError::State(text));
            }
        }
    }

    /// Waits (at most [`PREVIOUS_WAIT`]) until the run this one was admitted after has ended, then lets go of it.
    async fn after_previous(run: &Run) {
        let previous = lock(&run.previous).clone();
        if let Some(previous) = previous {
            let mut done = previous.done.subscribe();
            let _ = tokio::time::timeout(PREVIOUS_WAIT, done.wait_for(|done| *done)).await;
        }
        *lock(&run.previous) = None;
    }

    /// The run's body panicked (C#'s catch of an unexpected exception): the pane is told why and that the run ended in an error, its
    /// waiting requests settle, its closures let go of it, and its child is closed.
    async fn panicked(inner: &Inner, run: &Run, text: &str) {
        let emit = inner.options.emit.clone();
        run.finalizing.store(true, Ordering::SeqCst);
        user_question::close(run, inner);
        run.cancel.cancel();
        if !run.finished.load(Ordering::SeqCst) {
            Self::log(run, &emit, "error", text);
            if run.request.kind != "shell" {
                let summary = strings::get("run.activity.error");
                Self::activity(run, &emit, &activity::make(&run.activity_id, &run.request.provider, "turn", "error", &summary));
            }
            let _node = lock(&run.node_gate);
            run.finished.store(true, Ordering::SeqCst);
            emit(RunEvent::state(&run.request.session_id, "error", None));
        }
        *lock(&run.tracker) = None;
        *lock(&run.turn_reopened) = None;
        *lock(&run.parser) = None;
        let channel = lock(&run.permissions).take();
        if let Some(channel) = channel {
            channel.cancel_all();
        }
        let codex = lock(&run.codex).take();
        if let Some(codex) = codex {
            codex.cancel_all();
        }
        let dialogs = lock(&run.pi_dialogs).take();
        if let Some(dialogs) = dialogs {
            dialogs.cancel_all();
        }
        let acp = lock(&run.acp).take();
        if let Some(acp) = acp {
            acp.cancel_all();
            acp.drain();
        }
        let child = lock(&run.child).take();
        if let Some(child) = child {
            let _ = child.close().await;
        }
    }

    /// C# `ExecuteAsync`: the run's work and its `finally` but the last steps (those are [`RunEnd`]'s). The start's failure, if any.
    async fn run_body(inner: Arc<Inner>, run: Arc<Run>) -> Option<RunError> {
        let emit = inner.options.emit.clone();
        let request = run.request.clone();
        let provider = request.provider.clone();
        let graph_dirty = Arc::new(AtomicBool::new(false));
        let tracker: Option<SharedSink> =
            match (&inner.options.graph, request.kind != "shell" && GRAPH_PROVIDERS.contains(&provider.as_str())) {
                (Some(factory), true) => {
                    let (dirty, owner, run_ref) = (graph_dirty.clone(), inner.clone(), run.clone());
                    let run_id = request.graph_run_id.clone().filter(|id| wire::identifier(id)).unwrap_or_else(wire::new_id);
                    let sink = factory.start(GraphStart {
                        run_id,
                        input: request.input.clone(),
                        source: request.source.clone(),
                        provider: provider.clone(),
                        model: phase_models::effective_model(&request),
                        effort: request.settings.as_ref().map(|s| s.effort.clone()),
                        node: Arc::new(move |node| {
                            dirty.store(true, Ordering::SeqCst);
                            Exec::hand_over(&owner, &run_ref, node);
                        }),
                    });
                    Some(Arc::new(Mutex::new(sink)))
                }
                _ => None,
            };
        *lock(&run.tracker) = tracker.clone();
        let parser = Arc::new(OutputParser::new(&provider, &run.activity_id, Self::parser_hooks(&inner, &run, tracker.clone())));
        *lock(&run.parser) = Some(parser.clone());
        // pi's dialogs reach the pane's question card where a pane can answer it; a headless run cancels them.
        if provider == "pi"
            && request.kind != "shell"
            && let Some(permission) = inner.options.permission_requested.clone()
        {
            let (write_run, emit_run, timer_run) = (run.clone(), run.clone(), Arc::downgrade(&run));
            let row = Arc::downgrade(&parser);
            let (warning_run, warning_emit) = (run.clone(), emit.clone());
            let dialogs = Arc::new(PiDialogChannel::new(
                &request.session_id,
                PiDialogHooks {
                    write: Arc::new(move |text| write_run.pi_write(text)),
                    emit: Arc::new(move |value| {
                        if !emit_run.finished.load(Ordering::SeqCst) {
                            permission(value);
                        }
                    }),
                    activity: Arc::new(move |value, state| {
                        if let Some(parser) = row.upgrade() {
                            parser.permission_activity(value, state);
                        }
                    }),
                    warning: Arc::new(move |message| Exec::log(&warning_run, &warning_emit, "system", message)),
                    // pi answers a dialog with a deadline itself when it passes: the card goes then too. The wait holds no run (its
                    // stdin among it) and ends with the run.
                    timer: Some(Arc::new(move |id: &str, seconds: f64| {
                        let Some(mut ended) = timer_run.upgrade().map(|run| run.done.subscribe()) else { return };
                        let (run, id) = (timer_run.clone(), id.to_string());
                        tokio::spawn(async move {
                            tokio::select! {
                                _ = tokio::time::sleep(Duration::from_secs_f64(seconds.min(86_400.0))) => {}
                                _ = ended.wait_for(|done| *done) => return,
                            }
                            if let Some(dialogs) = run.upgrade().and_then(|run| run.pi_dialogs()) {
                                dialogs.timed_out(&id);
                            }
                        });
                    })),
                },
            ));
            *lock(&run.pi_dialogs) = Some(dialogs.clone());
            parser.set_pi_dialogs(Some(dialogs));
        }
        let todo_run_id = match &tracker {
            Some(tracker) => Some(lock(tracker).run_id()),
            None => request.graph_run_id.clone().filter(|id| wire::identifier(id)),
        };
        let todos = match &inner.options.antigravity_home {
            Some(home) => TodoProgressTracker::with_antigravity_home(request.todo_progress.as_ref(), home),
            None => TodoProgressTracker::new(request.todo_progress.as_ref()),
        };
        let exec = Arc::new(Exec {
            inner: inner.clone(),
            run: run.clone(),
            parser,
            tracker,
            graph_dirty,
            graph_gate: Mutex::new(()),
            graph_stop: Cancel::new(),
            todos: Mutex::new(todos),
            background: Mutex::new(BackgroundTaskTracker::new(None)),
            plan_gate: Mutex::new(()),
            todo_run_id,
            children: Mutex::new(Children::default()),
            hermes_saves: HermesSaves::default(),
            emit: emit.clone(),
        });
        let reopened = exec.clone();
        *lock(&run.turn_reopened) = Some(Arc::new(move || {
            let _gate = lock(&reopened.plan_gate);
            if !reopened.run.finished.load(Ordering::SeqCst)
                && let Some(work) = lock(&reopened.background).reopen()
            {
                (reopened.emit)(RunEvent { background: Some(work), ..RunEvent::new(&reopened.run.request.session_id, "background") });
            }
        }));
        let mut mod_connection: Option<Arc<Connection>> = None;
        let mut staged: Option<StagedAttachments> = None;
        let mut graph_task: Option<tokio::task::JoinHandle<()>> = None;
        let outcome = exec.execute(&mut mod_connection, &mut staged, &mut graph_task).await;
        let start_failure = match outcome {
            Ok(()) => None,
            Err(Failure::Cancelled) => {
                exec.end(if run.protocol_failed.load(Ordering::SeqCst) { "error" } else { "stopped" }).await;
                Some(RunError::Cancelled(strings::get("run.activity.stopped")))
            }
            Err(Failure::Declined(message)) => {
                Self::log(&run, &emit, "system", &message);
                exec.end("stopped").await;
                Some(RunError::Cancelled(message))
            }
            Err(Failure::NotAllowed(message)) => {
                run.repo_refused.store(true, Ordering::SeqCst);
                Self::log(&run, &emit, "error", &message);
                exec.end("error").await;
                Some(RunError::State(message))
            }
            Err(Failure::Error(message)) => {
                Self::log(&run, &emit, "error", &message);
                exec.end(if run.cancel.is_cancelled() && !run.protocol_failed.load(Ordering::SeqCst) { "stopped" } else { "error" }).await;
                Some(RunError::State(message))
            }
        };
        // finally
        exec.graph_stop.cancel();
        if let Some(task) = graph_task {
            let _ = task.await;
        }
        *lock(&run.tracker) = None;
        // The run's closures hold the run: let them go with it.
        *lock(&run.turn_reopened) = None;
        *lock(&run.parser) = None;
        let channel = lock(&run.permissions).take();
        if let Some(channel) = channel {
            channel.cancel_all();
        }
        let codex = lock(&run.codex).take();
        if let Some(codex) = codex {
            codex.cancel_all();
        }
        let dialogs = lock(&run.pi_dialogs).take();
        if let Some(dialogs) = dialogs {
            dialogs.cancel_all();
        }
        exec.parser.set_pi_dialogs(None);
        // The channel's callbacks hold the run: let them go with it, once every one it queued is delivered.
        let acp = lock(&run.acp).take();
        if let Some(acp) = acp {
            acp.cancel_all();
            acp.drain();
        }
        if let Some(connection) = mod_connection {
            connection.dispose();
        }
        let child = lock(&run.child).take();
        if let Some(child) = child {
            let _ = child.close().await;
        }
        if let Some(staged) = staged
            && let Err(error) = staged.dispose()
        {
            let key = if error.kind() == std::io::ErrorKind::PermissionDenied {
                "run.error.attachmentCleanupForbidden"
            } else {
                "run.error.attachmentCleanupFailed"
            };
            Self::log(&run, &emit, "error", &strings::get(key));
        }
        start_failure
    }

    fn parser_hooks(inner: &Arc<Inner>, run: &Arc<Run>, tracker: Option<SharedSink>) -> ParserHooks {
        let emit = inner.options.emit.clone();
        let (log_run, log_emit) = (run.clone(), emit.clone());
        let (assistant_run, assistant_emit) = (run.clone(), emit.clone());
        let (resume_run, resume_emit, resume_inner) = (run.clone(), emit.clone(), inner.clone());
        let (activity_run, activity_emit) = (run.clone(), emit.clone());
        let (usage_run, usage_emit) = (run.clone(), emit.clone());
        let (entry_run, entry_emit) = (run.clone(), emit.clone());
        let file_original: Option<crate::parser::FileOriginalHook> = match (&inner.options.file_originals, &tracker) {
            (Some(originals), Some(tracker)) if run.request.provider == "claude" && run.request.kind == "claude" => {
                let (originals, owner) = (originals.clone(), run.clone());
                let graph_run_id = lock(tracker).run_id();
                Some(Arc::new(move |path: &str, tool: &str, result: &Value| {
                    let root = lock(&owner.workspace_root).clone();
                    if let Some(root) = root {
                        originals(&owner.request.session_id, &graph_run_id, &root, path, tool, result);
                    }
                }))
            }
            _ => None,
        };
        // The parser's shown reply is the graph's answer (Antigravity's reply, an ACP agent's streamed text).
        let answer =
            tracker.clone().map(|tracker| Arc::new(move |text: &str| lock(&tracker).antigravity_answer(text)) as crate::parser::AnswerHook);
        // The card goes out before the run's last status (M/ProcessRunner.swift antigravityPermission), once the stdout pump has judged it
        // off the parser's thread.
        let card_run = run.clone();
        let antigravity_permission: crate::parser::AntigravityCardHook = Arc::new(move |card| {
            if !card_run.finished.load(Ordering::SeqCst) && card_run.request.kind == "claude" {
                lock(&card_run.antigravity_cards).push(card);
            }
        });
        let requested_resume = if run.request.provider == "gemini" { run.request.resume_id.clone() } else { None };
        let (graph_activity, graph_images) = (tracker.clone(), tracker);
        ParserHooks {
            log: Some(Arc::new(move |kind, text| Exec::log(&log_run, &log_emit, kind, text))),
            assistant: Some(Arc::new(move |text, phase| Exec::phased_log(&assistant_run, &assistant_emit, "assistant", text, phase))),
            resume: Some(Arc::new(move |id| {
                // MC-204: the session a run started in Code Mode is named: the pane is told once for it, and the runs that continue it
                // are not told again (MC-214).
                if resume_run.code_mode_starting.load(Ordering::SeqCst) {
                    let told = (resume_run.request.session_id.clone(), id.to_lowercase());
                    if lock(&resume_inner.code_mode_told).insert(told) {
                        Exec::log(&resume_run, &resume_emit, "system", &strings::get("run.notice.codeModeStarted"));
                    }
                }
                resume_emit(RunEvent { resume_id: Some(id.to_string()), ..RunEvent::new(&resume_run.request.session_id, "resume") })
            })),
            activity: Some(Arc::new(move |value| Exec::activity(&activity_run, &activity_emit, &value))),
            usage: Some(Arc::new(move |value| {
                if !usage_run.finalizing.load(Ordering::SeqCst) {
                    usage_emit(RunEvent { usage: Some(value), ..RunEvent::new(&usage_run.request.session_id, "usage") });
                }
            })),
            image_entry: Some(Arc::new(move |entry| {
                if !entry_run.finished.load(Ordering::SeqCst) {
                    entry_emit(RunEvent::entry(&entry_run.request.session_id, entry));
                }
            })),
            graph_activity: graph_activity.map(|tracker| {
                Arc::new(move |value: &AgentActivity, tool: Option<&str>| lock(&tracker).activity(value, tool))
                    as crate::parser::GraphActivityHook
            }),
            graph_images: graph_images.map(|tracker| {
                Arc::new(move |entry: &LogEntry, tool: Option<&str>, parent: Option<&str>| lock(&tracker).images(entry, tool, parent))
                    as crate::parser::GraphImagesHook
            }),
            images: if run.request.kind == "shell" { None } else { inner.options.images.clone() },
            file_original,
            pi_reply: (run.request.provider == "pi").then(|| {
                let reply_run = run.clone();
                Arc::new(move |text: &str| reply_run.pi_write(text)) as crate::parser::PiReplyHook
            }),
            answer,
            antigravity_permission: Some(antigravity_permission),
            requested_resume,
        }
    }

    fn cancelled(&self) -> std::result::Result<(), Failure> {
        if self.run.cancel.is_cancelled() { Err(Failure::Cancelled) } else { Ok(()) }
    }

    /// `ReadPlanMode`: the checklist, the background tasks and the turn's end of one frame.
    fn read_plan_mode(&self, frame: &Value) {
        let _gate = lock(&self.plan_gate);
        if self.run.finished.load(Ordering::SeqCst) {
            return;
        }
        let session = &self.run.request.session_id;
        if let Some(progress) = lock(&self.todos).consume(frame) {
            let progress = mighty_core::model::TodoProgress { run_id: self.todo_run_id.clone(), ..progress };
            (self.emit)(RunEvent { todos: Some(progress), ..RunEvent::new(session, "todos") });
        }
        if self.run.request.provider != "claude" {
            return;
        }
        self.check_recorded_tasks(frame);
        let mut background = lock(&self.background);
        if let Some(work) = background.consume(frame) {
            (self.emit)(RunEvent { background: Some(work), ..RunEvent::new(session, "background") });
        }
        if meta::text(frame, "type") == Some("result")
            && !stream::is_notification_result(frame)
            && meta::top_level(frame)
            && let Some(ended) = background.turn_ended()
        {
            (self.emit)(RunEvent { background: Some(ended), ..RunEvent::new(session, "background") });
        }
    }

    /// The checklist's tasks checked against Claude Code's own record of them ([`crate::claude_tasks`]) when the run starts (its init
    /// frame) and when its turn ends. At the start a correction is the pane's list as an earlier request left it, so it is put on that
    /// request (its `run_id`): a task that finished while the app was not watching is then done before this request's first step, and
    /// never drawn as one of its steps.
    fn check_recorded_tasks(&self, frame: &Value) {
        let kind = meta::text(frame, "type");
        let start = kind == Some("system") && meta::text(frame, "subtype") == Some("init");
        let end = kind == Some("result") && !stream::is_notification_result(frame) && meta::top_level(frame);
        if !start && !end {
            return;
        }
        let Some(session_id) = meta::text(frame, "session_id") else { return };
        let ids = lock(&self.todos).task_ids();
        if ids.is_empty() {
            return;
        }
        let environment = lock(&self.children).environment.clone().unwrap_or_default();
        let Some(home) = crate::claude_tasks::home_of(&environment) else { return };
        let config = crate::claude_tasks::config_folder(&environment, &home);
        let Some(folder) = crate::claude_tasks::folder(&config, session_id) else { return };
        let Some(recorded) = crate::claude_tasks::read(&folder, &ids) else { return };
        let mut todos = lock(&self.todos);
        let earlier = todos.last_progress().and_then(|p| p.run_id.clone());
        let Some(progress) = todos.reconcile(&recorded) else { return };
        drop(todos);
        let run_id = if start { earlier } else { self.todo_run_id.clone() };
        let progress = mighty_core::model::TodoProgress { run_id, ..progress };
        (self.emit)(RunEvent { todos: Some(progress), ..RunEvent::new(&self.run.request.session_id, "todos") });
    }

    fn background_running(&self) -> bool {
        let _gate = lock(&self.plan_gate);
        !work::running(&lock(&self.background).work()).is_empty()
    }

    /// `PublishGraph`: the live graph when it changed since the last one sent; false once the run is ending. The graph's loop reads the
    /// sub-agents' files first, on a blocking thread of its own ([`Exec::read_children`]).
    fn publish_graph(&self) -> bool {
        let _gate = lock(&self.graph_gate);
        if self.run.finalizing.load(Ordering::SeqCst) || self.run.finished.load(Ordering::SeqCst) {
            return false;
        }
        if self.graph_dirty.swap(false, Ordering::SeqCst)
            && let Some(tracker) = &self.tracker
        {
            let mut sink = lock(tracker);
            if let Some(live) = sink.build_run(true) {
                (self.emit)(RunEvent { graph_run: Some(live), ..RunEvent::new(&self.run.request.session_id, "graph_run") });
                for notice in sink.take_notice_runs(true) {
                    (self.emit)(RunEvent { graph_run: Some(notice), ..RunEvent::new(&self.run.request.session_id, "graph_run") });
                }
            }
        }
        true
    }

    /// `ReadChildren(closing)`: the run's sub-agents read from the CLI's own files through the graph ([`GraphSink::read_children`]):
    /// agy's stream names each sub-agent's conversation but not its work (M/ProcessRunner.swift watchAntigravitySubagents), and Codex's
    /// sub-agents are in its session files. Called on a blocking thread (the graph's loop gives it one, `finish` runs on one): the
    /// tracker is locked only to ask what is due and to merge what was read, never while the files are read, so the run's output, its
    /// cards and their answers go on meanwhile (C#'s watchers poll outside the tracker's lock and lock it only in `CodexSession` /
    /// `AntigravitySession`). One read at a time, `children` held throughout; none once the run is ending but the closing one, and
    /// none after it. Observation is optional: a file changing under it must never fail the actual CLI turn, so a failed read stops the
    /// reading for the rest of the run (C#'s `watcherDisabled`; the watcher the read took along is dropped with it).
    fn read_children(&self, closing: bool) {
        let Some(tracker) = &self.tracker else { return };
        let mut children = lock(&self.children);
        if children.disabled || children.closed || !closing && self.run.finalizing.load(Ordering::SeqCst) {
            return;
        }
        if closing {
            children.closed = true;
        }
        let failed = {
            let Some(environment) = &children.environment else { return };
            let sources =
                ChildSources { environment, antigravity_brain: children.antigravity_brain.as_deref(), namespace: &self.run.activity_id };
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let read = lock(tracker).read_children(&sources, closing)?;
                Some(read())
            }));
            match read {
                Ok(Some(found)) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lock(tracker).merge_children(found))).is_err(),
                Ok(None) => false,
                Err(_) => true,
            }
        };
        if failed {
            children.disabled = true;
        }
    }

    /// [`Exec::finish`] on a blocking thread: its closing read of the sub-agents' files can be large (C#'s `Finish` runs on a pool
    /// thread). A panic in it is the run's own, as before.
    async fn end(self: &Arc<Self>, state: &'static str) {
        let exec = self.clone();
        if let Err(failed) = tokio::task::spawn_blocking(move || exec.finish(state)).await
            && let Ok(panic) = failed.try_into_panic()
        {
            std::panic::resume_unwind(panic);
        }
    }

    /// `Finish`: the run's last events — background work that never reported an end, the rows still open, the turn, the graph,
    /// and its status (with "authentication" when an error is a lost sign-in).
    fn finish(&self, state: &str) {
        let run = &self.run;
        let request = &run.request;
        run.finalizing.store(true, Ordering::SeqCst);
        user_question::close(run, &self.inner);
        self.graph_stop.cancel();
        // The pump takes no line from now on: what the ACP channel queued before (a card, the end of a reply) goes out first, and the
        // picker a Hermes session offered is on disk before the run's end is told.
        if let Some(acp) = run.acp() {
            acp.drain();
        }
        self.saved_hermes_models();
        if request.provider == "claude" && request.kind != "shell" {
            let _gate = lock(&self.plan_gate);
            if !run.finished.load(Ordering::SeqCst)
                && let Some(last) = lock(&self.background).finish()
            {
                (self.emit)(RunEvent { background: Some(last), ..RunEvent::new(&request.session_id, "background") });
            }
        }
        let _gate = lock(&self.graph_gate);
        self.parser.flush();
        self.parser.finish_activities(state == "stopped");
        if request.kind != "shell" {
            let summary = match state {
                "completed" => strings::get("run.activity.completed"),
                "stopped" => strings::get("run.activity.stopped"),
                _ => strings::get("run.activity.error"),
            };
            Self::activity(run, &self.emit, &activity::make(&run.activity_id, &request.provider, "turn", state, &summary));
        }
        self.read_children(true);
        if let Some(tracker) = &self.tracker {
            let mut sink = lock(tracker);
            sink.finish(state);
            if let Some(graph_run) = sink.build_run(false) {
                (self.emit)(RunEvent { graph_run: Some(graph_run), ..RunEvent::new(&request.session_id, "graph_run") });
            }
            for notice in sink.take_notice_runs(false) {
                (self.emit)(RunEvent { graph_run: Some(notice), ..RunEvent::new(&request.session_id, "graph_run") });
            }
        }
        let _node = lock(&run.node_gate);
        run.finished.store(true, Ordering::SeqCst);
        // pi's and an ACP agent's lost sign-in is read from their stream, where a later message, a retry or a later turn clears it
        // (OutputParser.AuthenticationFailure).
        let authentication =
            state == "error" && (run.authentication_failure.load(Ordering::SeqCst) || self.parser.authentication_failure());
        // MC-604: first, as nothing of the agent's own ran that could have failed.
        if state == "error" && run.repo_refused.load(Ordering::SeqCst) {
            (self.emit)(RunEvent::state(&request.session_id, state, Some(failure::REPO_CONFIG_REASON)));
        // MC-426: the pane's card offers the two ways on; nothing goes on by itself (the billing party would change).
        } else if state == "error" && run.account_switch.load(Ordering::SeqCst) {
            (self.emit)(RunEvent::state(&request.session_id, state, Some(failure::ACCOUNT_SWITCH_REASON)));
        } else if authentication {
            (self.emit)(RunEvent::state(&request.session_id, state, Some("authentication")));
        } else if state == "error"
            && let Some(mut limit) = lock(&run.usage_limit).clone()
        {
            limit.merge_reset(lock(&run.rate_limit_rejected_reset).clone());
            (self.emit)(RunEvent::state_usage_limit(&request.session_id, state, limit.resets_at, limit.resets_at_epoch));
        } else {
            (self.emit)(RunEvent::state(&request.session_id, state, None));
        }
    }

    /// `CloseChannel`: every waiting request settles and the CLI's stdin ends.
    fn close_channel(&self) {
        let channel = {
            let _gate = lock(&self.run.input_gate);
            let Some(channel) = lock(&self.run.permissions).take() else { return };
            if let Some(input) = lock(&self.run.input).as_ref() {
                input.close();
            }
            channel
        };
        channel.cancel_all();
    }

    /// MC-214/MC-215: the pane's one line that this run continues its session in Code Mode, once for the pane and the session. A run
    /// taken back from the daemon was started, and told of, by an earlier app (an SSH machine's held run read again says it again).
    fn tell_code_mode_continued(&self) {
        let request = &self.run.request;
        let Some(session) = request.resume_id.as_deref() else { return };
        let told = (request.session_id.clone(), session.to_lowercase());
        if !request.adopted && lock(&self.inner.code_mode_told).insert(told) {
            Self::log(&self.run, &self.emit, "system", &strings::get("run.notice.codeModeContinued"));
        }
    }

    /// `SettleInput`: at a settle point the input closes when the request answered, nothing runs in the background and the CLI is
    /// idle (or never says).
    fn settle_input(&self) {
        let state = lock(&self.run.cli_state).clone();
        if stream::closes_input(self.run.turn_result_seen.load(Ordering::SeqCst), self.background_running(), state.as_deref()) {
            self.close_channel();
        }
    }

    /// `Consume`: one frame for the graph, the plan mode trackers, the sign-in signals and the parser.
    fn consume(&self, line: &str) {
        let line = self.run.redacted(line);
        let request = &self.run.request;
        let mut shown: Option<String> = None;
        if let Ok(frame) = serde_json::from_str::<Value>(&line) {
            shown = if request.provider == "claude" { stream::present_failure(&frame) } else { None };
            let presented = shown.as_deref().and_then(|s| serde_json::from_str::<Value>(s).ok());
            if let Some(tracker) = &self.tracker {
                let (before, after) = {
                    let mut sink = lock(tracker);
                    let before = sink.notice_revision();
                    sink.frame(&request.provider, presented.as_ref().unwrap_or(&frame));
                    (before, sink.notice_revision())
                };
                // A notice turn's run reaches the pane before the turn's lines, which it then takes.
                if before != after {
                    self.publish_graph();
                }
            }
            match request.provider.as_str() {
                "claude" => {
                    if let Some(state) = stream::session_state(&frame) {
                        *lock(&self.run.cli_state) = Some(state);
                    }
                    self.read_plan_mode(&frame);
                    // As on the Mac, only the run's own turn decides: never a sub-agent's frame or a background notification's result.
                    if !stream::is_notification_result(&frame) && meta::top_level(&frame) {
                        let kind = meta::text(&frame, "type");
                        if kind == Some("rate_limit_event") {
                            if let Some(reset) = failure::claude_rate_limit_event_reset(&frame) {
                                *lock(&self.run.rate_limit_rejected_reset) = Some(reset);
                            } else if meta::prop(&frame, "rate_limit_info")
                                .and_then(|info| meta::text(info, "status"))
                                .is_some_and(|s| s.eq_ignore_ascii_case("allowed"))
                            {
                                *lock(&self.run.rate_limit_rejected_reset) = None;
                            }
                        }
                        if kind == Some("result") {
                            self.run.account_switch.store(failure::claude_account_switch(&frame), Ordering::SeqCst);
                        } else if failure::claude_account_switch(&frame) {
                            self.run.account_switch.store(true, Ordering::SeqCst);
                        }
                        if kind == Some("result") {
                            let text = lock(&self.run.authentication_failure_text).clone();
                            let lost = failure::claude(&frame) || failure::claude_repeating(&frame, text.as_deref());
                            self.run.authentication_failure.store(lost, Ordering::SeqCst);
                            let ul_text = lock(&self.run.usage_limit_text).clone();
                            let limit = failure::claude_usage_limit_frame(&frame)
                                .or_else(|| failure::claude_usage_limit_repeating(&frame, ul_text.as_deref()));
                            if limit.is_none() && frame.get("is_error").and_then(Value::as_bool) != Some(true) {
                                *lock(&self.run.rate_limit_rejected_reset) = None;
                            }
                            *lock(&self.run.usage_limit) = limit;
                        } else {
                            if failure::claude(&frame) {
                                self.run.authentication_failure.store(true, Ordering::SeqCst);
                            }
                            if let Some(limit) = failure::claude_usage_limit_frame(&frame) {
                                *lock(&self.run.usage_limit) = Some(limit);
                            }
                        }
                        if kind == Some("result") || kind == Some("assistant") && meta::text(&frame, "error").is_some_and(|e| !e.is_empty())
                        {
                            *lock(&self.run.authentication_failure_text) = failure::claude_failure_text(&frame);
                            *lock(&self.run.usage_limit_text) = failure::claude_usage_limit_failure_text(&frame);
                        }
                    }
                }
                // An agent's plan, else its tool calls, as the request's steps (agy's from task.md or task boundaries first; pi has no plan).
                "opencode" | "hermes" | "gemini" | "pi" => self.read_plan_mode(&frame),
                "codex" => {
                    self.read_plan_mode(&frame);
                    match meta::text(&frame, "type") {
                        Some("turn.completed") => {
                            self.run.authentication_failure.store(false, Ordering::SeqCst);
                            *lock(&self.run.usage_limit) = None;
                        }
                        Some(kind @ ("turn.failed" | "error")) => {
                            let message = meta::text(&frame, "message")
                                .or_else(|| meta::text_of(meta::prop(&frame, "error"), "message"))
                                .unwrap_or("");
                            let info = meta::text_of(meta::prop(&frame, "error"), "codexErrorInfo").unwrap_or("");
                            let combined = if info.is_empty() { message.to_string() } else { format!("{message} ({info})") };
                            if kind == "turn.failed" {
                                self.run.authentication_failure.store(failure::codex(&combined), Ordering::SeqCst);
                                *lock(&self.run.usage_limit) = failure::codex_usage_limit_text(&combined);
                            } else {
                                if failure::codex(&combined) {
                                    self.run.authentication_failure.store(true, Ordering::SeqCst);
                                }
                                if let Some(limit) = failure::codex_usage_limit_text(&combined) {
                                    *lock(&self.run.usage_limit) = Some(limit);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.parser.parse(shown.as_deref().unwrap_or(&line));
    }

    /// The Mods bridge's callback: the event to the graph and the parser while the run is current.
    fn receive_mod(&self, value: &Value) {
        if self.run.finalizing.load(Ordering::SeqCst) || self.run.cancel.is_cancelled() {
            return;
        }
        let current = lock(&self.inner.runs).get(&self.run.request.session_id).is_some_and(|r| Arc::ptr_eq(r, &self.run));
        if !current {
            return;
        }
        if let Some(tracker) = &self.tracker
            && let Some(event) = ModMetadata::read(value)
        {
            lock(tracker).mod_event(&event);
        }
        self.parser.receive_mod(value);
    }

    /// MC-33: an agent run of an SSH workspace: the provider's CLI by its bare name on the far side's login `PATH`, with the arguments
    /// a local run has minus what only this computer has (the Mods plugin folder and its bridge, the per-pane MCP servers, attachments'
    /// local copies). Claude's approval channel works through ssh's pipes as it does locally.
    #[allow(clippy::too_many_arguments, reason = "the launch's parts the run engine reads back after it")]
    fn ssh_launch(
        &self,
        ssh: &crate::ssh::SshLaunch,
        request: &StartRunRequest,
        environment: &mut BTreeMap<String, String>,
        input: &mut String,
        interactive: &mut bool,
        held: &mut Option<String>,
        staged: Option<&StagedAttachments>,
    ) -> std::result::Result<mighty_platform::SpawnRequest, Failure> {
        let provider = request.provider.as_str();
        if !crate::ssh::supported_provider(provider) {
            return Err(Failure::Error(strings::get_with("ssh.run.error.provider", &[("name", providers::name(provider))])));
        }
        // MC-40: the attachments were uploaded to the machine; the prompt and the arguments name its copies as a local run's name
        // the local ones (Claude's pictures and PDFs go inline in its first message, as locally).
        if let Some(staged) = staged {
            let mut asked = request.clone();
            if provider == "pi"
                && let Some(mem) = crate::model::memory_block(request.memory_context.as_deref())
            {
                asked.input = format!("{}\n\n{mem}", request.input);
            }
            *input = staged.input_for(&asked);
        }
        let mut launch = request.clone();
        if provider == "gemini" {
            *input = crate::checklist::with_instruction(input, request);
            launch.checklist = false;
            if let Some(mem) = crate::model::memory_block(request.memory_context.as_deref()) {
                *input = format!("{input}\n\n{mem}");
                launch.memory_context = None;
            }
        }
        if provider == "pi" && staged.is_none() {
            if let Some(mem) = crate::model::memory_block(request.memory_context.as_deref()) {
                *input = format!("{input}\n\n{mem}");
            }
            *input = ProviderInput::pi_startup(input, &[]);
        }
        if let Some(words) = left_out_instructions(request) {
            *input = format!("{input}\n\n{words}");
        }
        let mut arguments = match staged {
            Some(staged) => staged.arguments_for(&launch, "")?,
            None => providers::arguments(&launch, "", None)?,
        };
        crate::ssh::without_local_plugin(&mut arguments);
        *interactive = self.inner.options.permission_requested.is_some() && provider == "claude";
        if *interactive {
            ProviderInput::host_prompts(&mut arguments);
            environment.insert("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS".into(), "1".into());
        }
        let effort = request.settings().effort;
        if provider == "claude" && effort != "default" {
            environment.insert("CLAUDE_CODE_EFFORT_LEVEL".into(), effort);
        }
        // MC-40: the CLI runs held on the far side (it outlives a dropped connection); the direct request is the fallback.
        // MC-205: a Claude run that continues a session lets the far side say whether that session ran in Code Mode (its record is
        // there, not here) and starts with Code Mode on only then.
        // Code Mode's switch is the app's to give a Claude run only: another CLI keeps the far side's own value, never this computer's.
        if provider != "claude" {
            environment.remove(crate::code_mode::ENV);
        }
        let mut program = providers::executable(provider);
        // MC-599: a Codex whose folder could not be read is told on the far side, by its real path there, not to trust it.
        if provider == "codex" && request.leave_out.is_some() && request.codex_trust.is_none() {
            arguments.splice(0..0, ["-c".into(), mighty_core::ssh::repo_config::UNTRUSTED_CODEX.into(), "codex".into()]);
            program = "sh";
        }
        let script = match request.resume_id.as_deref().filter(|_| provider == "claude") {
            Some(session) => ssh.continuing_script(program, &arguments, environment, session),
            None => ssh.run_script(program, &arguments, environment),
        }
        .map_err(Failure::Error)?;
        let launch = ssh.script_request(&script, environment);
        *held = Some(script);
        Ok(launch)
    }

    /// MC-34: the run's sandbox, when its workspace has it on: its proxy and gate started, its profile written and `launch` wrapped
    /// (MC-42 on Windows: the approved changes checked and `launch` given the restricted token). Whether the run is sandboxed. A Mac
    /// without `sandbox-exec`, or a sandbox that cannot be made, refuses the run.
    async fn sandbox(
        self: &Arc<Self>,
        workspace: &Workspace,
        request: &StartRunRequest,
        folder: &str,
        launch: &mut mighty_platform::SpawnRequest,
        agent_io_socket: Option<PathBuf>,
    ) -> std::result::Result<bool, Failure> {
        use crate::sandbox::{self, Block, gate};
        let Some(host) = self.inner.options.sandbox.clone() else { return Ok(false) };
        let Some(setup) = host.setup(workspace, request) else { return Ok(false) };
        // The person turned the sandbox on: off the Mac, or without sandbox-exec, the run is refused rather than started unsandboxed.
        if !sandbox::supported() {
            return Err(Failure::Error(strings::get("sandbox.warning.unsupported")));
        }
        if !sandbox::available() {
            return Err(Failure::Error(strings::get("sandbox.warning.unavailable")));
        }
        let run = Arc::downgrade(&self.run);
        let (emit, session) = (self.emit.clone(), request.session_id.clone());
        let permission = self.inner.options.permission_requested.clone();
        let windows_host = host.clone();
        let card_run = run.clone();
        let hooks = gate::GateHooks {
            card: Arc::new(move |value| {
                if let Some(sink) = &permission
                    && card_run.upgrade().is_some()
                {
                    sink(value);
                }
            }),
            blocked: Arc::new(move |target, reason| {
                let what = target.label();
                let block = Block { kind: "network".into(), what: what.clone(), reason: reason.to_string(), at: time::now_o() };
                host.blocked(&session, &block);
                if let Some(run) = run.upgrade() {
                    let summary = strings::get_with("sandbox.network.blocked", &[("what", &what), ("reason", reason)]);
                    let row = activity::make(&wire::new_id(), &run.request.provider, "web", "error", &summary);
                    Self::activity(&run, &emit, &AgentActivity { tool_name: Some("Sandbox".into()), ..row });
                }
            }),
        };
        // MC-42: Windows has its own preparation (the approved changes, the restricted token); the Mac's profile is unchanged.
        let prepared = if cfg!(windows) {
            sandbox::prepare_windows(&setup, windows_host, &request.provider, &request.session_id, Path::new(folder), launch, hooks).await
        } else {
            sandbox::prepare(&setup, &request.provider, &request.session_id, Path::new(folder), launch, agent_io_socket, hooks).await
        };
        match prepared {
            Ok(prepared) => {
                if self.inner.options.permission_requested.is_none()
                    && let Some(gate) = &prepared.gate
                {
                    // No card can be shown: a host off the list is refused at once.
                    gate.refuse_unlisted();
                }
                *lock(&self.run.sandbox) = Some(Arc::new(prepared));
                Self::log(&self.run, &self.emit, "system", &strings::get("sandbox.started"));
                Ok(true)
            }
            Err(reason) => Err(Failure::Error(strings::get_with("sandbox.error.prepare", &[("reason", &reason)]))),
        }
    }

    async fn scan(agent: Agent, folder: &str, own: &repo_config::Own) -> Found {
        let (path, own) = (PathBuf::from(folder), own.clone());
        // A read that failed half-way is no "nothing there".
        let scan = tokio::task::spawn_blocking(move || repo_config::scan(agent, &path, &own));
        scan.await.unwrap_or_else(|_| Found::unknown(Path::new(folder)))
    }

    /// What the run's folder holds: here, or on its SSH machine (None: the machine did not say).
    async fn look(&self, place: &RepoPlace<'_>) -> std::result::Result<Option<Found>, Failure> {
        match place.ssh {
            None => Ok(Some(Self::scan(place.agent, place.folder, &place.own).await)),
            Some(ssh) => {
                let processes = self.inner.providers.processes();
                tokio::select! {
                    found = repo_config::remote::scan(processes.as_ref(), ssh, place.agent, place.environment) => Ok(found),
                    _ = self.run.cancel.cancelled() => Err(Failure::Cancelled),
                }
            }
        }
    }

    /// MC-592: what the folder makes the agent run by itself, and whether this run may use it: `leave_out` when it may not, else what
    /// was seen, to be looked at again as the process starts. The person may take their time over the card; a stop ends the wait.
    /// MC-604: an agent that cannot leave it out is not started ([`Self::not_started`]).
    async fn repo_gate(
        &self,
        request: &StartRunRequest,
        workspace: &Workspace,
        place: &RepoPlace<'_>,
    ) -> std::result::Result<RepoGated, Failure> {
        let desktop = request.source.as_ref().is_some_and(|source| source.kind == mighty_core::model::RequestSourceKind::Desktop);
        let attended = desktop && !request.unattended && request.delegation_worktree_root.is_none();
        let host = place.ssh.map(|ssh| ssh.target.to_string());
        let trust =
            |found: &Found, trusted: bool| (place.agent == Agent::Codex).then(|| CodexTrust { trusted, projects: found.projects.clone() });
        let mut looked = self.look(place).await?;
        let mut refused = false;
        // Content that changes under the card is asked about again, a few times.
        for _ in 0..5 {
            let Some(found) = &looked else { break };
            // An SSH machine's folder is told of even when it holds nothing: what it held before the app asked is allowed once.
            let allowed = match &self.inner.options.repo_gate {
                _ if found.is_empty() && host.is_none() => true,
                Some(gate) => {
                    let ask = RepoAsk {
                        agent: place.agent,
                        host: host.clone(),
                        session_id: request.session_id.clone(),
                        workspace: workspace.clone(),
                        found: found.clone(),
                        attended,
                    };
                    tokio::select! {
                        allowed = gate(ask) => allowed,
                        _ = self.run.cancel.cancelled() => return Err(Failure::Cancelled),
                    }
                }
                None => false,
            };
            self.cancelled()?;
            if found.is_empty() {
                return Ok(RepoGated { seen: Some(found.clone()), ..RepoGated::default() });
            }
            if !allowed {
                refused = true;
                break;
            }
            let now = self.look(place).await?;
            if now.as_ref().is_some_and(|now| now.sources == found.sources) {
                return Ok(RepoGated { leave_out: None, trust: trust(found, true), seen: now });
            }
            looked = now;
        }
        let name = providers::name(&request.provider);
        if !place.agent.can_leave_out() {
            return Err(Self::not_started(strings::provider_label(&request.provider), host.as_deref(), looked.as_ref(), refused, attended));
        }
        let Some(found) = looked else {
            let host = host.unwrap_or_default();
            Self::log(
                &self.run,
                &self.emit,
                "system",
                &strings::get_with("run.notice.repoConfigNotChecked", &[("host", &host), ("agent", name)]),
            );
            return Ok(RepoGated { leave_out: Some(LeaveOut::unread()), ..RepoGated::default() });
        };
        let count = found.count().to_string();
        let words = match place.agent {
            Agent::Claude => strings::get_with("run.notice.repoConfigLeftOut", &[("count", &count)]),
            _ => strings::get_with("run.notice.repoConfigLeftOutAgent", &[("count", &count), ("agent", name)]),
        };
        Self::log(&self.run, &self.emit, "system", &words);
        let folder = place.ssh.map_or_else(|| place.folder.to_string(), |_| found.folder.to_string_lossy().into_owned());
        Ok(RepoGated { leave_out: Some(LeaveOut::new(&folder, &found)), trust: trust(&found, false), seen: None })
    }

    /// MC-604: why an agent that cannot leave the folder's things out was not started. `found`: None when the machine did not say;
    /// `refused`: not allowed, else it kept changing.
    fn not_started(name: &str, host: Option<&str>, found: Option<&Found>, refused: bool, attended: bool) -> Failure {
        let Some(found) = found else {
            let values = [("host", host.unwrap_or_default()), ("agent", name)];
            return Failure::NotAllowed(strings::get_with("run.error.repoConfigNotChecked", &values));
        };
        if !refused {
            return Failure::NotAllowed(strings::get("run.error.repoConfigChanged"));
        }
        if attended {
            return Failure::Declined(strings::get_with("run.notice.repoConfigDeclined", &[("agent", name)]));
        }
        Failure::NotAllowed(found.not_allowed(name))
    }

    async fn execute(
        self: &Arc<Self>,
        mod_connection: &mut Option<Arc<Connection>>,
        staged: &mut Option<StagedAttachments>,
        graph_task: &mut Option<tokio::task::JoinHandle<()>>,
    ) -> std::result::Result<(), Failure> {
        let run = self.run.clone();
        let inner = self.inner.clone();
        let mut request = run.request.clone();
        let provider = request.provider.clone();
        let codex_approvals = provider == "codex" && request.settings().permission_mode == "onRequest";
        // The request's diagram block appears the moment the run starts, before the workspace, the CLI or the environment is found.
        if self.tracker.is_some() {
            self.graph_dirty.store(true, Ordering::SeqCst);
            self.publish_graph();
        }
        let mut workspace = (inner.options.resolve_workspace)(request.workspace_id.clone()).await?;
        let registered = workspace.clone();
        self.cancelled()?;
        if workspace.remote.is_some() {
            return Err(Failure::Error(strings::get("run.error.approvedWorkspaceOnly")));
        }
        // MC-33: an SSH workspace's CLI runs on the far side; this computer owns the `ssh` that carries it.
        let mut ssh = match (&workspace.ssh, &inner.options.ssh) {
            (None, _) => None,
            (Some(_), None) => return Err(Failure::Error(strings::get("ssh.run.error.unavailable"))),
            (Some(_), Some(resolve)) => Some(resolve(&workspace).map_err(Failure::Error)?),
        };
        // MC-47: an SSH pane in its own worktree runs in that worktree's folder on the machine.
        if let (Some(launch), Some(folder)) = (ssh.as_mut(), request.working_folder.as_ref()) {
            if !mighty_core::ssh::valid_remote_dir(folder) {
                return Err(Failure::Error(strings::get("run.blocked.worktreeMissing")));
            }
            launch.dir = folder.clone();
        }
        if request.kind == "claude"
            && request.memory_context.is_none()
            && let Some(lookup) = &inner.options.memory_for_workspace
        {
            request.memory_context = lookup(&workspace);
        }
        if let Some(folder) = request.working_folder.as_ref().filter(|_| ssh.is_none()) {
            if !Path::new(folder).is_dir() {
                return Err(Failure::Error(strings::get("run.blocked.worktreeMissing")));
            }
            workspace.path = Some(folder.clone());
        }
        let workspace_path = workspace.path().to_string();
        *lock(&self.parser.image_root) = Some(workspace_path.clone());
        // A Claude run's Edit, Write and MultiEdit results name each file's content before the run changed it (FileChanges, W4).
        *lock(&run.workspace_root) = Some(workspace_path.clone());
        let providers = inner.providers.clone();
        tokio::select! {
            _ = providers.refresh_environment(true) => {}
            _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
        }
        let mut environment = providers.quiet_environment();
        // A pane worktree's own values (its PORT and folders), so two panes' dev servers do not collide (C# `PaneWorktree.Environment`).
        // MC-140: and no other pane's: an app started from a pane's terminal inherits that pane's values.
        let mut dropped: Vec<String> = vec![];
        if request.pane_environment.is_some() {
            environment.retain(|key, _| !crate::model::PANE_ENVIRONMENT_KEYS.contains(&key.as_str()));
        }
        for (key, value) in request.pane_environment.iter().flatten() {
            if crate::model::PANE_ENVIRONMENT_KEYS.contains(&key.as_str()) && !value.contains('\0') {
                environment.insert(key.clone(), value.clone());
            }
        }
        if request.pane_environment.is_some() {
            let keys = crate::model::PANE_ENVIRONMENT_KEYS.iter().filter(|key| !environment.contains_key(**key));
            dropped.extend(keys.map(|key| key.to_string()));
        }
        // MC-195: the app's Claude runs are headless, here and on an SSH machine: Code Mode stays off whatever the person's shell or
        // settings say (a shell pane's command is the person's own and keeps what they set).
        let mut starts_in_code_mode = false;
        if provider == "claude" && request.kind != "shell" {
            // MC-196: except the run that continues a session that ran in Code Mode, which Claude Code continues no other way. The
            // session's record is read on this computer; an SSH machine's is not here to read (MC-205: its far side looks).
            if ssh.is_none()
                && let Some(session) = request.resume_id.clone()
            {
                let (read, looked) = (environment.clone(), session.clone());
                let recorded = tokio::task::spawn_blocking(move || crate::code_mode::recorded(&read, &looked));
                request.code_mode = recorded.await.unwrap_or(false);
                self.cancelled()?;
                // MC-214: the pane says so, once for a session: the run's cards read as any run's (its stream has no `REPL`), and
                // a pane that goes on with its session passes no list that marks it (MC-211). A run taken back from the daemon was
                // started, and told of, by an earlier app.
                let told = (request.session_id.clone(), session.to_lowercase());
                if request.code_mode && !request.adopted && lock(&inner.code_mode_told).insert(told) {
                    Self::log(&run, &self.emit, "system", &strings::get("run.notice.codeModeContinued"));
                }
            }
            // MC-204: a new session the person starts in an agent pane on this computer, with 실험실's switch on (decided as the run
            // was accepted): Code Mode on, in `--settings` as for a continued run. The pane is told once the CLI names the session.
            starts_in_code_mode = request.pane_code_mode && ssh.is_none() && request.resume_id.is_none() && !request.fork_session;
            if starts_in_code_mode {
                request.code_mode = true;
            }
            let launch = match (request.code_mode, starts_in_code_mode) {
                (true, true) => crate::code_mode::Launch::pane(true, None),
                (true, false) => crate::code_mode::Launch::continued(),
                (false, _) => crate::code_mode::Launch::headless(),
            };
            launch.apply(&mut environment);
        }
        // MC-166: apply computer-use safety environment (telemetry off, bounded permission mode, browser content boundaries & confirm actions,
        // and unattended/read-only screen-hand denial signals) to every agent run (never a user's shell pane).
        if request.kind != "shell" {
            let effective_mode = request.permission_mode_override.clone().unwrap_or_else(|| request.settings().permission_mode);
            let policy_ctx = crate::computer_use::RunPolicyContext {
                permission_mode: effective_mode,
                unattended: request.unattended,
                provider: provider.clone(),
            };
            let home_env = environment
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("HOME"))
                .or_else(|| environment.iter().find(|(k, _)| k.eq_ignore_ascii_case("USERPROFILE")))
                .map(|(_, v)| v.clone())
                .filter(|h| !h.is_empty())
                .or_else(|| std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok().filter(|h| !h.is_empty()));
            let manifest = if ssh.is_none() {
                home_env
                    .as_deref()
                    .map(|h| Path::new(h).join(".config").join("mightycode").join("computer-use-manifest.json"))
                    .filter(|p| p.is_file())
            } else {
                None
            };
            crate::computer_use::apply_safety_env(&mut environment, &policy_ctx, manifest.as_deref());
            // A local chat opts into the host's per-action confirmations, never unmediated screen CLIs.
            if request.local_computer_actions.is_some() {
                environment.insert("MIGHTY_COMPUTER_USE_SCREEN_DENIED".into(), "1".into());
            }
            // MC-252: deny shims first on PATH, so the screen-hand CLIs stop by name even where the CLI asks nothing
            // (Claude `bypassPermissions`, Codex `approval_policy=never`). The far side of an SSH run has its own PATH.
            if ssh.is_none()
                && let Some(home) = home_env
            {
                crate::computer_use::prepend_screen_denied_shims(&mut environment, Path::new(&home));
            }
        }
        {
            let mut children = lock(&self.children);
            if request.kind != "shell" {
                children.environment = Some(environment.clone());
            }
            if provider == "gemini" {
                let home =
                    inner.options.antigravity_home.clone().or_else(crate::antigravity::permissions::user_profile).unwrap_or_default();
                children.antigravity_brain = Some(antigravity_records::brain(&home));
            }
        }
        if self.tracker.is_some() {
            let exec = self.clone();
            *graph_task = Some(tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        _ = exec.graph_stop.cancelled() => return,
                    }
                    // `PublishGraph(true)`: the sub-agents' files first, read on a blocking thread, then the graph.
                    let reader = exec.clone();
                    let _ = tokio::task::spawn_blocking(move || reader.read_children(false)).await;
                    if !exec.publish_graph() {
                        return;
                    }
                }
            }));
        }
        let mut interactive = false;
        // MC-592: what the folder held when this run was allowed to use it.
        let mut repo_seen: Option<(Agent, repo_config::Own, Found)> = None;
        let mut agent_io_socket = None;
        let mut held: Option<String> = None;
        let mut held_attachments: Option<String> = None;
        // Keep the one-shot tool instruction out of login recovery, handoffs and the saved transcript.
        let mut input = match request.computer_target() {
            Some(target) => format!("{}\n{}", target.instruction(), request.input),
            None => request.input.clone(),
        };
        // An ACP run's request as launched (a Hermes session that cannot be continued is started anew), Hermes's notice about its
        // session and its clarify tool.
        let mut acp_launch: Option<StartRunRequest> = None;
        let mut hermes_notice: Option<String> = None;
        let mut hermes_questions = QuestionTool::default();
        // Read once: the launch below must quote the arguments PowerShell was given, never hand its text to cmd /s /c.
        let power_shell =
            inner.options.powershell_commands.as_deref().filter(|_| request.kind == "shell" && os::windows() && ssh.is_none());
        let launch: mighty_platform::SpawnRequest = if let Some(system) = power_shell {
            let (binary, arguments) = power_shell_launch(&request.input, system).map_err(Failure::Error)?;
            // The command runs in the shared folder: nothing there may stand in for a program it names.
            let mut shell_environment = environment.clone();
            shell_environment.insert("NoDefaultCurrentDirectoryInExePath".into(), "1".into());
            providers
                .processes()
                .cli_request(Path::new(&binary), &arguments, Path::new(&workspace_path), &shell_environment)
                .map_err(|e| Failure::Error(e.to_string()))?
        } else if let Some(ssh) = &ssh {
            if request.kind == "shell" {
                ssh.shell_request(&request.input, &environment)
            } else {
                // MC-40: the attachments go up to the machine first (each through ssh's standard input), kept as the run's copies.
                let mut uploaded = None;
                if let Some(files) = request.attachment_list() {
                    let processes = providers.processes();
                    let (copies, tag) = tokio::select! {
                        done = crate::ssh_held::upload(processes.as_ref(), ssh, files) => done.map_err(Failure::Error)?,
                        _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
                    };
                    held_attachments = Some(tag);
                    uploaded = Some(copies);
                }
                // MC-599: last before the start, as the machine is not asked again.
                if let Some(agent) = Agent::of(&provider).filter(|_| crate::ssh::supported_provider(&provider) && !request.adopted) {
                    let own = repo_config::Own::default();
                    let place = RepoPlace { agent, folder: &ssh.dir, own, ssh: Some(ssh), environment: &environment };
                    let gated = self.repo_gate(&request, &registered, &place).await?;
                    (request.leave_out, request.codex_trust) = (gated.leave_out, gated.trust);
                }
                let launch =
                    self.ssh_launch(ssh, &request, &mut environment, &mut input, &mut interactive, &mut held, uploaded.as_ref())?;
                if uploaded.is_some() {
                    *staged = uploaded;
                }
                launch
            }
        } else if request.kind == "shell" {
            providers.processes().shell_request(&request.input, Path::new(&workspace_path), &environment)
        } else {
            let command = tokio::select! {
                command = providers.find(&provider) => command,
                _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
            };
            let command = command
                .ok_or_else(|| Failure::Error(strings::get_with("run.error.cliNotInstalled", &[("name", providers::name(&provider))])))?;
            self.cancelled()?;
            // MC-204: the pane is told that the session this run starts goes on only in Code Mode when the CLI is known to have it (one
            // without Code Mode ignores the variable, and its session is an ordinary one).
            let has_code_mode =
                providers::version_triple(command.version.as_deref()).is_some_and(|version| version >= crate::code_mode::MINIMUM_VERSION);
            if starts_in_code_mode && has_code_mode && !request.adopted {
                run.code_mode_starting.store(true, Ordering::SeqCst);
            }
            // MC-592: a run taken back from the daemon was started, and decided on, by an earlier app.
            if let Some(agent) = Agent::of(&provider).filter(|_| !request.adopted) {
                let own = repo_config::Own::of(&environment);
                let place = RepoPlace { agent, folder: &workspace_path, own: own.clone(), ssh: None, environment: &environment };
                let gated = self.repo_gate(&request, &registered, &place).await?;
                (request.leave_out, request.codex_trust) = (gated.leave_out, gated.trust);
                repo_seen = gated.seen.map(|seen| (agent, own, seen));
            }
            if codex_approvals && !providers::supports_codex_approvals(command.version.as_deref()) {
                return Err(Failure::Error("Codex approval requests require stable Codex CLI 0.153.4 or later.".into()));
            }
            // OpenCode 1 (`opencode-ai`) shares the command but not the files, permissions or credentials: it is replaced, not run.
            if provider == "opencode" && !agents::opencode_supported(command.version.as_deref()) {
                let version = command.version.clone().unwrap_or_default();
                return Err(Failure::Error(strings::get_with("run.error.opencodeV1", &[("version", &version)])));
            }
            // Hermes asks questions only with its clarify tool on for editor sessions: looked at once per launch.
            if provider == "hermes" && !request.adopted {
                hermes_questions = tokio::select! {
                    found = agents::hermes_ensure_question_tool(&providers, &command, &environment, &workspace_path) => found,
                    _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
                };
            }
            let settings = request.settings();
            if settings.effort != "default" || phase_models::main_effort(&request).is_some() {
                let runtime = providers.get_runtime(false, Some(&workspace_path)).await;
                self.cancelled()?;
                if let Some(catalog) = runtime.providers.iter().find(|p| p.id == provider).map(|p| p.model_catalog.clone()) {
                    request = phase_models::resolve_effort(&request, &catalog);
                    let effort = request.settings().effort;
                    if let Some(tracker) = &self.tracker {
                        lock(tracker).note_effort(&effort);
                    }
                    if let Some(refusal) = providers::effort_refusal(
                        &provider,
                        &phase_models::effective_model(&request),
                        &effort,
                        &catalog,
                        Some(&request.registered_models),
                    ) {
                        return Err(Failure::Error(refusal));
                    }
                }
            }
            if provider == "claude" {
                if !providers::supports_mods(command.version.as_deref()) {
                    return Err(Failure::Error(strings::get("run.error.modsVersionRequired")));
                }
                let plugin = PathBuf::from(&inner.options.plugin_directory).join(".claude-plugin").join("plugin.json");
                if inner.options.plugin_directory.is_empty() || !plugin.is_file() {
                    return Err(Failure::Error(strings::get("run.error.modsResourceMissing")));
                }
                let exec = Arc::downgrade(self);
                let receive: crate::mods::Receive = Box::new(move |value| {
                    if let Some(exec) = exec.upgrade() {
                        exec.receive_mod(value);
                    }
                });
                // MC-38: a run taken back from the background daemon posts to the registration its CLI was started with.
                let kept_bridge = request.kept.as_ref().map(|kept| kept.part("bridge").clone()).filter(|kept| !kept.is_null());
                let connection = match (request.adopted, kept_bridge) {
                    (true, Some(kept)) => {
                        let text = |name: &str| kept.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
                        inner.bridge.adopt(receive, true, &text("id"), &text("token"), &text("url")).await.ok()
                    }
                    (true, None) => None,
                    (false, _) => Some(inner.bridge.register(receive, true).await?),
                };
                environment.insert("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS".into(), "1".into());
                if let Some(connection) = &connection {
                    environment.insert("MIGHTY_CLAUDE_BRIDGE_URL".into(), connection.url.clone());
                    environment.insert("MIGHTY_CLAUDE_BRIDGE_TOKEN".into(), connection.token.clone());
                    let bridge_token = connection.token.clone();
                    run.add_redactor(Arc::new(move |text: &str| text.replace(&bridge_token, BRIDGE_TOKEN_REDACTED)));
                    environment.insert("MIGHTY_CLAUDE_RUN_ID".into(), connection.id.clone());
                    *lock(&run.kept_bridge) = Some(json!({"id": connection.id, "token": connection.token, "url": connection.url}));
                }
                for key in ["MIGHTY_CLAUDE_ACTIVITY", "MIGHTY_CLAUDE_USAGE", "MIGHTY_CLAUDE_GRAPH"] {
                    environment.insert(key.into(), "1".into());
                }
                let effort = request.settings().effort;
                if effort != "default" {
                    environment.insert("CLAUDE_CODE_EFFORT_LEVEL".into(), effort);
                }
                *mod_connection = connection;
            }
            let pi_mem_block = if provider == "pi" { crate::model::memory_block(request.memory_context.as_deref()) } else { None };
            if let Some(files) = request.attachment_list() {
                let files = files.to_vec();
                let attachments = tokio::task::spawn_blocking(move || StagedAttachments::create(&files))
                    .await
                    .map_err(|e| Failure::Error(e.to_string()))??;
                // Kept before the stop is looked at, so a stop right after the staging still removes the copies.
                if let Some(mem) = &pi_mem_block {
                    let mut pi_req = request.clone();
                    pi_req.input = format!("{}\n\n{mem}", request.input);
                    input = attachments.input_for(&pi_req);
                } else {
                    input = attachments.input_for(&request);
                }
                *staged = Some(attachments);
                self.cancelled()?;
            }
            if provider == "pi" && staged.is_none() {
                if let Some(mem) = &pi_mem_block {
                    input = format!("{input}\n\n{mem}");
                }
                input = ProviderInput::pi_startup(&input, &[]);
            }
            // pi exits on a session it cannot find (one that never got an answer is not written): such a pane starts a new session.
            let mut launch = request.clone();
            let codex_user_dev_instructions = provider == "codex"
                && (request.computer_use_guidance
                    || crate::checklist::wanted(&request)
                    || crate::model::memory_block(request.memory_context.as_deref()).is_some())
                && {
                    let home = crate::antigravity::permissions::user_profile();
                    crate::checklist::codex_sets_developer_instructions(&environment, home.as_deref(), Path::new(&workspace_path))
                };
            // The checklist switch's words: agy's after its stdin line; Codex's as its developer instructions (providers::arguments),
            // or after the prompt when the user's own Codex config sets those, which `-c` would replace.
            if provider == "gemini" || codex_user_dev_instructions {
                input = crate::checklist::with_instruction(&input, &request);
                launch.checklist = false;
            }
            if codex_user_dev_instructions && request.computer_use_guidance {
                input = format!("{input}\n\n{}", crate::computer_use::guidance_block(request.unattended));
                launch.computer_use_guidance = false;
            }
            if (provider == "gemini" || codex_user_dev_instructions)
                && let Some(mem) = crate::model::memory_block(request.memory_context.as_deref())
            {
                input = format!("{input}\n\n{mem}");
                launch.memory_context = None;
            }
            if let Some(words) = left_out_instructions(&request) {
                input = format!("{input}\n\n{words}");
            }
            if provider == "pi"
                && let (Some(resume), Some(sessions)) = (&request.resume_id, &inner.options.pi_sessions)
                && !sessions(resume, &workspace_path, &environment)
            {
                launch.resume_id = None;
            }
            let mut arguments = if providers::is_acp(&provider) {
                let mode = request.settings().permission_mode;
                // Hermes fixes `--yolo` when a session starts: a session that started with it is not continued by a pane that asks (it
                // would not ask), one that started without it keeps asking; a session whose first request never got an answer is not
                // continued (it keeps the provider it was made with and fails again); a pane that asks does not continue one whose
                // receipt cannot be read. `state.db` is read on a blocking thread.
                if provider == "hermes"
                    && !request.adopted
                    && let Some(resume) = launch.resume_id.clone()
                {
                    let (count, full) = match inner.options.hermes_session.clone() {
                        Some(read) => {
                            let (environment, session) = (environment.clone(), resume.clone());
                            tokio::task::spawn_blocking(move || read(&environment, &session)).await.unwrap_or((None, None))
                        }
                        None => (None, None),
                    };
                    self.cancelled()?;
                    let (resume_id, notice) = agents::hermes_resume(&resume, &mode, count, full);
                    launch.resume_id = resume_id;
                    hermes_notice = notice.map(strings::get);
                }
                // OpenCode 2's rules for this run only, read after the user's own config; Hermes's `--yolo` for a session this run
                // creates.
                if provider == "opencode" {
                    let mut instructions: Vec<String> = providers::agent_file(agents::OPENCODE_QUESTION_INSTRUCTIONS).into_iter().collect();
                    // MC-599: not allowed here: the folder's own configuration stays out, its `AGENTS.md` does not.
                    if let Some(out) = &request.leave_out {
                        environment.insert(repo_config::others::OPENCODE_WITHOUT_FOLDER.into(), "1".into());
                        instructions.extend(out.instructions.iter().map(|path| path.to_string_lossy().into_owned()));
                    }
                    environment.insert("OPENCODE_CONFIG_CONTENT".into(), agents::opencode_config_content(&mode, &instructions));
                } else {
                    agents::hermes_apply(&mode, &mut environment);
                }
                // The attachments travel in the channel's prompt, not as arguments.
                let arguments = providers::arguments(&launch, &inner.options.plugin_directory, None)?;
                acp_launch = Some(launch);
                arguments
            } else {
                // An approval run's pictures go in its turn (`localImage`), not as `--image`.
                match staged.as_ref().filter(|_| !codex_approvals) {
                    Some(staged) => staged.arguments_for(&launch, &inner.options.plugin_directory)?,
                    None => providers::arguments(&launch, &inner.options.plugin_directory, None)?,
                }
            };
            let needs_computer = request.computer_target().is_some();
            if matches!(provider.as_str(), "claude" | "codex")
                && let Some(factory) = &inner.options.binding
                && let Some(binding) = factory(&request, &workspace)
            {
                if needs_computer && (binding.arguments.is_empty() || binding.kept.is_none()) {
                    if let Some(cleanup) = binding.ended {
                        cleanup();
                    }
                    return Err(Failure::Error(strings::get("computerUse.start.unavailable")));
                }
                if provider == "codex"
                    && !codex_approvals
                    && inner.options.permission_requested.is_some()
                    && !request.input.starts_with('/')
                {
                    input.push_str("\n\n");
                    input.push_str(crate::checklist::ASK_USER_NOTE);
                }
                run.add_redactor(binding.redact.clone());
                *lock(&run.binding_ended) = binding.ended;
                *lock(&run.kept_binding) = binding.kept;
                agent_io_socket = binding.agent_io_socket;
                environment.extend(binding.environment);
                arguments.extend(binding.arguments);
            } else if needs_computer {
                return Err(Failure::Error(strings::get("computerUse.start.unavailable")));
            }
            // Host prompts over stdio only where the approval card exists.
            interactive = inner.options.permission_requested.is_some() && provider == "claude";
            if interactive {
                ProviderInput::host_prompts(&mut arguments);
                // The CLI's authoritative "turn over, no background agent left" signal.
                environment.insert("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS".into(), "1".into());
            }
            let mut all = command.prefix.clone();
            all.extend(arguments);
            providers
                .processes()
                .cli_request(Path::new(&command.binary), &all, Path::new(&workspace_path), &environment)
                .map_err(|e| Failure::Error(e.to_string()))?
        };
        self.cancelled()?;
        let mut launch = launch;
        launch.env_remove.extend(dropped);
        if let Some(find) = inner.options.chrome_for_testing {
            let browser = if ssh.is_none() && request.kind != "shell" && !request.adopted {
                tokio::task::spawn_blocking(find).await.unwrap_or_default()
            } else {
                None
            };
            crate::computer_use::apply_testing_browser(&mut launch, browser.as_deref());
            self.cancelled()?;
        }
        // MC-34: an agent run of a workspace with the sandbox on starts under it (never a shell pane's command, never an SSH run, never a
        // run taken back: a sandboxed run is never kept, so its CLI was started without one).
        let sandboxed = if ssh.is_none() && request.kind != "shell" && !request.adopted {
            self.sandbox(&workspace, &request, &workspace_path, &mut launch, agent_io_socket).await?
        } else {
            false
        };
        self.cancelled()?;
        // MC-592: the CLI reads the folder again by itself, so what was decided on must still be what is there.
        // An SSH machine's folder was looked at a moment ago, with nothing but this computer's own work since.
        if let Some((agent, own, seen)) = repo_seen
            && Self::scan(agent, &workspace_path, &own).await.sources != seen.sources
        {
            let changed = strings::get("run.error.repoConfigChanged");
            return Err(if agent.can_leave_out() { Failure::Error(changed) } else { Failure::NotAllowed(changed) });
        }
        // MC-3: keyed by its pane, so the app's process host can hand it to the background daemon (where the person keeps work running
        // after the app closes). MC-38: every agent's run can be taken back by a later app (a delegated child's too), so each is kept
        // then; a shell pane's command is not, nor a sandboxed run: its proxy and gate are this app's (it ends with the app).
        let keep = request.kind != "shell" && !sandboxed;
        let key = crate::daemon::owner::run_key(&request.session_id, keep);
        // MC-38: a run taken back is the daemon's child attached where the earlier app let go of it, never one started anew.
        let child = if request.adopted {
            match providers.processes().attach_keyed(&key) {
                Some(attaching) => attaching.await,
                None => return Err(Failure::Error(strings::get("run.error.keptRunGone"))),
            }
        } else if let (Some(script), Some(ssh)) = (&held, &ssh) {
            // MC-40: held on the far side; a machine that cannot hold it runs it directly as before.
            // MC-40: snapshotted around the CLI as the request its graph run is (the review's key, as the originals' locally).
            let graph_run = self.tracker.as_ref().map(|t| lock(t).run_id());
            let snapshots = graph_run.as_deref().map(|run| (request.session_id.as_str(), run));
            match crate::ssh_held::spawn(providers.processes(), ssh.clone(), script, &key, snapshots, held_attachments.as_deref()).await {
                Ok(child) => Ok(child),
                Err(crate::ssh_held::Refused::Ssh(words)) => {
                    let failure = mighty_core::ssh::failure::classify(&words);
                    return Err(Failure::Error(strings::get_with(failure.key(), &[("host", &ssh.target.to_string())])));
                }
                Err(crate::ssh_held::Refused::Unsupported(_)) => providers.processes().spawn_keyed(launch, &key).await,
            }
        } else {
            providers.processes().spawn_keyed(launch, &key).await
        };
        let mut child = child.map_err(|e| Failure::Error(e.to_string()))?;
        let control = child.control();
        *lock(&run.child) = Some(control.clone());
        run.child_pid.store(child.id, Ordering::SeqCst);
        self.cancelled()?;
        let pipe = Arc::new(InputPipe::new(child.stdin.take()));
        *lock(&run.input) = Some(pipe.clone());
        if interactive {
            // Fail closed: the prompt itself is written only after a successful handshake, and a failure stops the run.
            let (write_run, write_pipe) = (run.clone(), pipe.clone());
            let emit_run = run.clone();
            let permission = inner.options.permission_requested.clone();
            let parser = self.parser.clone();
            let (warning_run, warning_emit) = (run.clone(), self.emit.clone());
            let (fail_run, fail_emit) = (run.clone(), self.emit.clone());
            let (plan_run, plan_emit) = (run.clone(), self.emit.clone());
            let graph_run_id = self.tracker.as_ref().map(|t| lock(t).run_id());
            let launch_override = request.permission_mode_override.clone();
            let hooks = ChannelHooks {
                write: Arc::new(move |text| {
                    if write_run.finished.load(Ordering::SeqCst) || write_run.finalizing.load(Ordering::SeqCst) {
                        return Err(std::io::Error::other("The Claude input channel is closed."));
                    }
                    write_pipe.write(text)
                }),
                emit: Arc::new(move |value| {
                    if !emit_run.finished.load(Ordering::SeqCst)
                        && let Some(sink) = &permission
                    {
                        sink(value);
                    }
                }),
                activity: Arc::new(move |value, state| parser.permission_activity(value, state)),
                warning: Arc::new(move |message| Exec::log(&warning_run, &warning_emit, "system", message)),
                fail: Arc::new(move |message| Exec::fail_protocol(&fail_run, &fail_emit, message)),
                plan: Arc::new(move |record| {
                    if plan_run.finished.load(Ordering::SeqCst) {
                        return;
                    }
                    let record = mighty_core::model::PlanRecord {
                        graph_run_id: graph_run_id.clone().or(record.graph_run_id.clone()),
                        launch_override: launch_override.clone(),
                        ..record
                    };
                    plan_emit(RunEvent { plan: Some(record), ..RunEvent::new(&plan_run.request.session_id, "plan") });
                }),
                clock: Arc::new(mighty_core::time::DateTimeOffset::now),
            };
            // Files staged for Claude made the input a whole stream-json user frame already (`StagedAttachments.InputFor`, the Mac's
            // Attachments.swift `prepare`): it goes as it is; plain text is wrapped in one.
            let prompt = if staged.is_some() { input.clone() } else { ProviderInput::prompt_frame(&input) };
            let channel = ClaudePermissionChannel::new(&request.session_id, &prompt, hooks, &request.settings().permission_mode)
                .with_unattended(request.unattended)
                .with_computer_turn(ComputerTurn(Arc::downgrade(&run)));
            let channel = if request.adopted { channel.adopted() } else { channel };
            *lock(&run.permissions) = Some(Arc::new(channel));
            // MC-38: where the earlier app's watch on the CLI's turn was.
            if let Some(kept) = request.kept.as_ref().map(|kept| kept.part("claude")).filter(|_| request.adopted) {
                run.turn_result_seen.store(kept.get("turnResultSeen").and_then(Value::as_bool).unwrap_or(false), Ordering::SeqCst);
                *lock(&run.cli_state) = kept.get("cliState").and_then(Value::as_str).map(str::to_string);
            }
        }
        if codex_approvals {
            let images: Vec<String> = staged
                .as_ref()
                .map(|staged| {
                    let pictures = staged.files.iter().filter(|(attachment, _)| attachment.media_type.starts_with("image/"));
                    pictures.map(|(_, path)| path.to_string_lossy().into_owned()).collect()
                })
                .unwrap_or_default();
            let (write_run, write_pipe) = (run.clone(), pipe.clone());
            let consumer = Arc::downgrade(self);
            let emit_run = run.clone();
            let permission = inner.options.permission_requested.clone();
            let parser = self.parser.clone();
            let (warning_run, warning_emit) = (run.clone(), self.emit.clone());
            let (fail_run, fail_emit) = (run.clone(), self.emit.clone());
            let completed_pipe = pipe.clone();
            let hooks = CodexHooks {
                write: Arc::new(move |text| {
                    if !write_run.finished.load(Ordering::SeqCst) {
                        let _ = write_pipe.write(text);
                    }
                }),
                consume: Arc::new(move |line| {
                    if let Some(exec) = consumer.upgrade() {
                        exec.consume(line);
                    }
                }),
                // The channel's callbacks run in its caller right after its lock, none deferred (so none is left once the pumps are
                // done, and nothing needs draining as the ACP channel's queue does); a sink may answer at once, inside this call.
                emit: Arc::new(move |value| {
                    if !emit_run.finished.load(Ordering::SeqCst)
                        && let Some(sink) = &permission
                    {
                        sink(value);
                    }
                }),
                activity: Arc::new(move |value, state| parser.permission_activity(value, state)),
                warning: Arc::new(move |message| Exec::log(&warning_run, &warning_emit, "system", message)),
                fail: Arc::new(move |message| Exec::fail_protocol(&fail_run, &fail_emit, message)),
                completed: Arc::new(move || completed_pipe.close()),
            };
            let channel = Arc::new(CodexApprovalChannel::new(&request, &workspace_path, &input, images, hooks));
            *lock(&run.codex) = Some(channel.clone());
            if request.adopted {
                channel.restore(request.kept.as_ref().map(|kept| kept.part("codex")).unwrap_or(&Value::Null));
            }
        }
        if let Some(notice) = &hermes_notice {
            Self::log(&run, &self.emit, "system", notice);
        }
        if let Some(launch) = &acp_launch {
            let channel = self.start_acp(launch, &workspace_path, staged.as_ref(), &hermes_questions, &pipe, &control);
            *lock(&run.acp) = Some(channel.clone());
            if request.adopted {
                channel.restore(request.kept.as_ref().map(|kept| kept.part("acp")).unwrap_or(&Value::Null));
            }
        }
        (self.emit)(RunEvent::state(&request.session_id, "running", None));
        if request.kind != "shell" {
            let summary = strings::get_with("run.activity.running", &[("name", providers::name(&provider))]);
            Self::activity(&run, &self.emit, &activity::make(&run.activity_id, &provider, "turn", "running", &summary));
        }
        if self.tracker.is_some() {
            self.publish_graph();
        }
        let line_limit = if request.kind == "shell" {
            1024 * 1024
        } else if codex_approvals {
            codex_approval::MAXIMUM_FRAME_BYTES
        } else if run.acp().is_some() {
            acp::MAXIMUM_FRAME_BYTES
        } else {
            maximum_line_bytes(&provider)
        };
        let output = tokio::spawn(Self::pump_output(self.clone(), child.stdout.take(), line_limit));
        let error = tokio::spawn(Self::pump_error(self.clone(), child.stderr.take()));
        let hermes = provider == "hermes";
        if let Some(channel) = run.acp() {
            if !request.adopted {
                channel.start();
            }
            // An ACP agent boots its own server (and may refresh its model list) before it answers; Hermes may have to start its gateway
            // first.
            let exec = self.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(if hermes { 90 } else { 45 })) => {}
                    _ = exec.run.cancel.cancelled() => return,
                }
                if !exec.run.finished.load(Ordering::SeqCst) {
                    channel.initialization_timed_out();
                }
            });
        } else if interactive {
            if let Some(channel) = run.channel() {
                channel.start()?;
            }
            // Closes input once the CLI is silent for BackgroundIdleClose after the request's result with no background task running
            // and the CLI idle (or never saying): a turn it still says runs keeps its input. (C# RunManager.cs's watchdog closes
            // whatever the CLI last said of its session.)
            let idle = inner.options.background_idle_close;
            let exec = self.clone();
            tokio::spawn(async move {
                let step = Duration::from_millis((idle.as_millis() as u64 / 4).clamp(50, 1000));
                while exec.run.channel().is_some() && !exec.run.finished.load(Ordering::SeqCst) && !exec.run.cancel.is_cancelled() {
                    tokio::select! {
                        _ = tokio::time::sleep(step) => {}
                        _ = exec.run.cancel.cancelled() => return,
                    }
                    let quiet = lock(&exec.run.last_output).elapsed() >= idle;
                    let state = lock(&exec.run.cli_state).clone();
                    if quiet
                        && stream::closes_input(
                            exec.run.turn_result_seen.load(Ordering::SeqCst),
                            exec.background_running(),
                            state.as_deref(),
                        )
                    {
                        exec.close_channel();
                        return;
                    }
                }
            });
            let exec = self.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                    _ = exec.run.cancel.cancelled() => return,
                }
                if !exec.run.finished.load(Ordering::SeqCst)
                    && let Some(channel) = exec.run.channel()
                {
                    channel.initialization_timed_out();
                }
            });
        } else if let Some(codex) = run.codex() {
            // The channel writes the request itself, once its thread and turn are open; a turn not started in 15 s fails closed. A turn
            // taken back from the background daemon had its handshake.
            if !request.adopted {
                codex.start();
            }
            let exec = self.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                    _ = exec.run.cancel.cancelled() => return,
                }
                if !exec.run.finished.load(Ordering::SeqCst)
                    && let Some(codex) = exec.run.codex()
                {
                    codex.initialization_timed_out();
                }
            });
        } else {
            // MC-38: a run taken back from the background daemon had its request (and pi its `get_state`) from the earlier app.
            if request.kind != "shell" && !request.adopted {
                let first = if provider == "gemini" {
                    let sent = if request.computer_use_guidance {
                        format!("{input}\n\n{}", crate::computer_use::guidance_block(request.unattended))
                    } else {
                        input.clone()
                    };
                    ProviderInput::antigravity_user_message(&sent)
                } else {
                    input.clone()
                };
                let _ = pipe.write(&first);
            }
            if provider == "pi"
                && request.adopted
                && let Some(kept) = request.kept.as_ref().map(|kept| kept.part("pi")).filter(|kept| !kept.is_null())
            {
                self.parser.restore_pi(kept.get("turn").unwrap_or(&Value::Null));
                if let Some(dialogs) = run.pi_dialogs() {
                    dialogs.restore(kept.get("dialogs").unwrap_or(&Value::Null));
                }
                if kept.get("inputClosed").and_then(Value::as_bool) == Some(true) {
                    run.pi_input_closed.store(true, Ordering::SeqCst);
                }
            }
            // pi reads get_state and the prompt, then keeps reading for a steer: stdin stays open until its turn ended and went quiet.
            if provider == "pi" {
                tokio::spawn(Self::close_pi_when_idle(self.clone()));
            } else {
                pipe.close();
            }
        }
        run.up.store(true, Ordering::SeqCst);
        if let Some(sender) = lock(&run.accepted).take() {
            let _ = sender.send(Ok(()));
        }
        // Hermes's turn runs in its gateway: a stop sends session/cancel first and ends the process a second later (stop_hermes), so the
        // run waits for the exit itself.
        let code = if hermes {
            control.wait().await.map_err(|e| Failure::Error(e.to_string()))?
        } else {
            tokio::select! {
                code = control.wait() => code.map_err(|e| Failure::Error(e.to_string()))?,
                _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
            }
        };
        self.cancelled()?;
        // Close descendants that inherited stdout after their parent exited.
        control.kill();
        let pumps = async {
            let _ = output.await;
            let _ = error.await;
        };
        tokio::select! {
            ended = tokio::time::timeout(Duration::from_secs(3), pumps) => {
                if ended.is_err() {
                    return Err(Failure::Error("The operation has timed out.".into()));
                }
            }
            _ = run.cancel.cancelled() => return Err(Failure::Cancelled),
        }
        // MC-38: let go of (the background daemon keeps it for a later app): no end of the run, so nothing of it reads as a failure here
        // (no channel's "exited early", no exit code); the pane shows it stopped until a later app takes it back.
        if control.let_go() {
            self.end("stopped").await;
            return Ok(());
        }
        // What the ACP channel queued from the agent's last lines reaches the parser before its flush.
        if let Some(acp) = run.acp() {
            acp.drain();
        }
        self.parser.flush();
        let codex = run.codex();
        if let Some(codex) = &codex {
            codex.flush();
        }
        let acp = run.acp();
        let acp_ending = run.acp_ending.load(Ordering::SeqCst);
        if let Some(acp) = &acp
            && !acp_ending
        {
            acp.flush();
        }
        self.close_channel();
        if mod_connection.as_ref().is_some_and(|c| c.received() == 0) {
            Self::log(&run, &self.emit, "system", &strings::get("run.warning.noModEvents"));
        }
        // An ACP server the runner ended after the prompt's answer did not fail (M/ProcessRunner.swift acpEnding).
        let exited_cleanly = code == 0 || acp_ending && acp.as_ref().is_some_and(|a| a.turn_completed());
        let state = if run.plan_cancelled.load(Ordering::SeqCst) {
            "stopped"
        } else if exited_cleanly
            && !self.parser.failed()
            && !run.protocol_failed.load(Ordering::SeqCst)
            && (!codex_approvals || codex.is_some_and(|c| c.turn_completed()))
            && acp.as_ref().is_none_or(|a| a.turn_completed() && !a.failed())
        {
            "completed"
        } else {
            "error"
        };
        self.end(state).await;
        Ok(())
    }

    /// `ClosePiWhenIdle`: closes a pi run's stdin (pi then exits) once its turn is over and it has been silent for a second:
    /// compaction and an automatic retry come right after `agent_end`.
    async fn close_pi_when_idle(exec: Arc<Exec>) {
        let run = &exec.run;
        while !run.finished.load(Ordering::SeqCst) && !run.cancel.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if !exec.parser.pi_turn_ended() || exec.parser.pi_turn_open() || lock(&run.last_output).elapsed() < Duration::from_secs(1) {
                continue;
            }
            let _gate = lock(&run.input_gate);
            run.pi_input_closed.store(true, Ordering::SeqCst);
            if let Some(input) = lock(&run.input).as_ref() {
                input.close();
            }
            return;
        }
    }

    /// The cards an Antigravity turn left (S-H1), each judged on a blocking thread — its file rules asked of the disk as the leases ask it
    /// before adding them, never on the parser's thread — then sent before the pump reads on, so before the run's last status.
    async fn publish_antigravity_cards(exec: &Arc<Exec>) {
        let cards = std::mem::take(&mut *lock(&exec.run.antigravity_cards));
        for card in cards {
            let rules = exec.inner.options.antigravity_rules.clone();
            let judged = tokio::task::spawn_blocking(move || match rules {
                Some(rules) => rules.judge(card),
                // No leases: nothing asks the disk, so no file rule is offered.
                None => crate::antigravity::permissions::judged(card, &mighty_platform::unsupported::Unsupported, &[]),
            })
            .await;
            let Ok(card) = judged else { continue };
            let run = &exec.run;
            if !run.finished.load(Ordering::SeqCst) && !run.finalizing.load(Ordering::SeqCst) {
                (exec.emit)(RunEvent {
                    antigravity_permission: Some(card),
                    ..RunEvent::new(&run.request.session_id, "antigravityPermission")
                });
            }
        }
    }

    async fn pump_output(exec: Arc<Exec>, reader: Option<ChildReader>, limit: usize) {
        let mut lines = Lines::new(reader, limit);
        let request = &exec.run.request;
        loop {
            match lines.next().await {
                Next::End => break,
                Next::TooLong => {
                    if request.kind != "shell" && !exec.run.finalizing.load(Ordering::SeqCst) {
                        match exec.run.acp() {
                            Some(acp) => acp.frame_too_large(),
                            None => Self::log(&exec.run, &exec.emit, "system", &strings::get("run.notice.lineTooLong")),
                        }
                    }
                }
                Next::Line(line) => {
                    if exec.run.finalizing.load(Ordering::SeqCst) {
                        continue;
                    }
                    if request.kind == "shell" {
                        Self::log(&exec.run, &exec.emit, "output", &line);
                        continue;
                    }
                    // MC-215: an SSH machine's script continues the session in Code Mode and says so in a line of its own, before
                    // the CLI's first. Never shown; the pane says it in the app's words, once for the pane and session (MC-214).
                    if request.provider == "claude" && line == mighty_core::ssh::command::CONTINUED_TOLD {
                        exec.tell_code_mode_continued();
                        continue;
                    }
                    if let Some(codex) = exec.run.codex() {
                        codex.receive(&line);
                        continue;
                    }
                    if let Some(acp) = exec.run.acp() {
                        exec.run.touch();
                        acp.receive(&line);
                        continue;
                    }
                    if let Some(channel) = exec.run.channel()
                        && let Err(error) = channel.receive(&line)
                    {
                        // A failed write to the CLI (the prompt, or an answer) ends this pump and the run in an error, as the exception
                        // that ends C#'s pump ends its run.
                        Self::fail_protocol(&exec.run, &exec.emit, error.message());
                        break;
                    }
                    if request.provider == "gemini" {
                        if !line.trim_start().starts_with('{') {
                            if failure::antigravity(&line) {
                                exec.run.authentication_failure.store(true, Ordering::SeqCst);
                            } else if let Some(limit) = failure::antigravity_usage_limit_text(&line) {
                                *lock(&exec.run.usage_limit) = Some(limit);
                            }
                        } else if failure::antigravity_succeeded(&line) {
                            exec.run.authentication_failure.store(false, Ordering::SeqCst);
                            *lock(&exec.run.usage_limit) = None;
                        }
                    }
                    // The CLI's own turn result is marked seen before anything of it reaches the pane (consume shows the turn's end and
                    // the background agents it leaves waiting): a steer sent on what the pane shows comes after the mark, so its reset
                    // holds. Touched first, so the idle close never acts on the mark before the line is read.
                    if exec.run.channel().is_some() && stream::is_turn_result(&line) {
                        exec.run.touch();
                        exec.run.computer_expired.store(true, Ordering::SeqCst);
                        exec.run.turn_result_seen.store(true, Ordering::SeqCst);
                    }
                    exec.consume(&line);
                    if request.provider == "gemini" {
                        Self::publish_antigravity_cards(&exec).await;
                    }
                    // EOF only after the CLI's own turn result; background tasks still running keep it open longer.
                    exec.run.touch();
                    if exec.run.channel().is_some() && stream::is_settle_point(&line) {
                        exec.settle_input();
                    }
                }
            }
        }
        // MC-38: the app let go of the run (the background daemon keeps it): every line up to where a later app takes it up was read, so
        // what that app needs is left with the daemon now, after anything this app wrote for those lines went and before its own
        // teardown could write more.
        let control = lock(&exec.run.child).clone();
        if let Some(control) = control.filter(|control| control.let_go()) {
            let kept = exec.kept_state();
            let input = lock(&exec.run.input).clone();
            if let Some(input) = input {
                input.hold().await;
            }
            control.leave(kept.to_string());
        }
    }

    /// MC-38: what a later app needs to take this run up ([`crate::model::KeptState`]): each channel's state and the requests still
    /// waiting, pi's turn, Claude's turn watch, the binding and the Mods bridge registration.
    fn kept_state(&self) -> Value {
        let run = &self.run;
        let mut kept = json!({"provider": run.request.provider});
        if let Some(codex) = run.codex() {
            kept["codex"] = codex.kept(KEPT_REQUEST_BYTES);
        }
        if let Some(acp) = run.acp() {
            kept["acp"] = acp.kept(KEPT_REQUEST_BYTES);
        }
        if run.request.provider == "pi" && run.request.kind != "shell" {
            let dialogs = run.pi_dialogs().map(|dialogs| dialogs.kept(KEPT_REQUEST_BYTES)).unwrap_or(Value::Null);
            kept["pi"] = json!({
                "turn": self.parser.pi_kept(),
                "dialogs": dialogs,
                "inputClosed": run.pi_input_closed.load(Ordering::SeqCst),
            });
        }
        if run.channel().is_some() {
            kept["claude"] = json!({
                "turnResultSeen": run.turn_result_seen.load(Ordering::SeqCst),
                "cliState": *lock(&run.cli_state),
            });
        }
        if let Some(binding) = lock(&run.kept_binding).clone() {
            kept["binding"] = binding;
        }
        if let Some(bridge) = lock(&run.kept_bridge).clone() {
            kept["bridge"] = bridge;
        }
        kept
    }

    async fn pump_error(exec: Arc<Exec>, reader: Option<ChildReader>) {
        let mut lines = Lines::new(reader, 1024 * 1024);
        let request = &exec.run.request;
        let mut hermes = (request.kind != "shell" && request.provider == "hermes").then(HermesStderrFilter::default);
        loop {
            match lines.next().await {
                Next::End => break,
                Next::TooLong => {}
                Next::Line(line) => {
                    // Only Antigravity reports a lost sign-in on stderr ("Error: authentication required. Run 'agy' to log in, then
                    // retry."), and that the conversation it was asked to continue is gone.
                    if exec.run.request.kind != "shell" && exec.run.request.provider == "gemini" {
                        if failure::antigravity(&line) {
                            exec.run.authentication_failure.store(true, Ordering::SeqCst);
                        }
                        exec.parser.antigravity_stderr(&line);
                    }
                    if exec.run.request.kind != "shell"
                        && let Some(limit) = failure::usage_limit_text(&exec.run.request.provider, &line)
                    {
                        *lock(&exec.run.usage_limit) = Some(limit);
                    }
                    // MC-426: Claude Code's stop before a conversation another sign-in began goes on under this one.
                    if request.kind != "shell" && request.provider == "claude" && failure::claude_account_switch_text(&line) {
                        exec.run.account_switch.store(true, Ordering::SeqCst);
                    }
                    // MC-200: Claude Code's refusal to continue a Code Mode session with Code Mode off, in the app's words: its own
                    // tell of `--settings`, which is not the person's to set in a pane.
                    if request.kind != "shell" && request.provider == "claude" && crate::code_mode::refused_for_off_value(&line) {
                        Self::log(&exec.run, &exec.emit, "error", &strings::get("run.error.codeModeResume"));
                        continue;
                    }
                    // Hermes logs to stderr (INFO lines, a traceback for every failed request): kept out of the pane.
                    if let Some(filter) = hermes.as_mut()
                        && !filter.keep(&line)
                    {
                        continue;
                    }
                    Self::log(&exec.run, &exec.emit, "output", &line);
                }
            }
        }
    }
}

impl From<Failure> for RunError {
    fn from(failure: Failure) -> RunError {
        match failure {
            Failure::Cancelled => RunError::Cancelled(String::new()),
            Failure::Declined(message) => RunError::Cancelled(message),
            Failure::Error(message) | Failure::NotAllowed(message) => RunError::State(message),
        }
    }
}

/// C# `RemoteCommandShell.Launch(command, systemFolder)`: Windows PowerShell from the system folder Windows reports, the text the one
/// argument after `-Command`; Err when the folder is not a full drive path (an empty, relative or drive-relative one would resolve
/// against the current folder).
pub fn power_shell_launch(command: &str, system_folder: &str) -> std::result::Result<(String, Vec<String>), String> {
    let b = system_folder.as_bytes();
    let full = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
        && !system_folder.contains(['"', '\0'])
        && !system_folder.split(['\\', '/']).any(|part| part == "." || part == "..");
    if !full {
        return Err("The system folder must be a full path.".into());
    }
    let binary = format!("{}\\WindowsPowerShell\\v1.0\\powershell.exe", system_folder.trim_end_matches(['\\', '/']));
    Ok((binary, vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), command.into()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cut_as_csharp_substring_cuts() {
        assert_eq!(utf16_chunks("abcdef", 4), ["abcd", "ef"]);
        assert_eq!(utf16_chunks("abc😀d", 4), ["abc\u{FFFD}", "\u{FFFD}d"]);
        assert_eq!(utf16_chunks("ab😀d", 4), ["ab😀", "d"]);
        assert!(utf16_chunks("", 4).is_empty());
    }

    #[test]
    fn run_redactor_composes_bridge_token_and_binding_redactors() {
        let request = StartRunRequest::new("s", "w", "claude", "hi");
        let run = Run {
            request,
            cancel: Cancel::new(),
            accepted: Mutex::new(None),
            up: Arc::new(AtomicBool::new(false)),
            child: Mutex::new(None),
            child_pid: AtomicU32::new(0),
            input: Mutex::new(None),
            input_gate: Mutex::new(()),
            permissions: Mutex::new(None),
            codex: Mutex::new(None),
            user_question: Mutex::new(None),
            pi_dialogs: Mutex::new(None),
            pi_input_closed: AtomicBool::new(false),
            acp: Mutex::new(None),
            acp_ending: AtomicBool::new(false),
            acp_input_closed: AtomicBool::new(false),
            parser: Mutex::new(None),
            tracker: Mutex::new(None),
            redact: Mutex::new(None),
            binding_ended: Mutex::new(None),
            kept_binding: Mutex::new(None),
            kept_bridge: Mutex::new(None),
            sandbox: Mutex::new(None),
            turn_reopened: Mutex::new(None),
            workspace_root: Mutex::new(None),
            bytes: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            activity_id: wire::new_id(),
            activity_bytes: AtomicUsize::new(0),
            finalizing: AtomicBool::new(false),
            code_mode_starting: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            plan_cancelled: AtomicBool::new(false),
            computer_expired: AtomicBool::new(false),
            turn_result_seen: AtomicBool::new(false),
            protocol_failed: AtomicBool::new(false),
            authentication_failure: AtomicBool::new(false),
            authentication_failure_text: Mutex::new(None),
            account_switch: AtomicBool::new(false),
            repo_refused: AtomicBool::new(false),
            usage_limit: Mutex::new(None),
            usage_limit_text: Mutex::new(None),
            rate_limit_rejected_reset: Mutex::new(None),
            cli_state: Mutex::new(None),
            last_output: Mutex::new(Instant::now()),
            node_gate: Mutex::new(()),
            done: watch::channel(false).0,
            antigravity_cards: Mutex::new(vec![]),
            previous: Mutex::new(None),
        };
        let bridge_token = "a".repeat(64);
        let pane_token = "b".repeat(64);
        let bt = bridge_token.clone();
        run.add_redactor(Arc::new(move |text: &str| text.replace(&bt, BRIDGE_TOKEN_REDACTED)));
        assert_eq!(
            run.redacted(&format!("leak {bridge_token} ok")),
            format!("leak {BRIDGE_TOKEN_REDACTED} ok"),
            "bridge token must be redacted even without an agent IO binding"
        );
        let pt = pane_token.clone();
        run.add_redactor(Arc::new(move |text: &str| text.replace(&pt, "<pane-token-redacted>")));
        assert_eq!(
            run.redacted(&format!("bridge={bridge_token} pane={pane_token}")),
            format!("bridge={BRIDGE_TOKEN_REDACTED} pane=<pane-token-redacted>"),
            "binding redactor must compose with bridge token redactor instead of replacing it"
        );
    }
}
