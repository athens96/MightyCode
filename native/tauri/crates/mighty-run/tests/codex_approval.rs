//! C# CodexApprovalVerification (MightyCode.Core.Tests/CodexApprovalVerification.cs): Codex's app-server approval channel driven by
//! its callbacks, and a RunManager run against a stand-in app-server (`mighty-fake-cli --codex-approval-fixture`, C#'s
//! `--codex-approval-fixture`) over the OS's ProcessHost (Windows'; the Mac's since M-A).

mod common;

use std::sync::{Arc, Mutex};

use mighty_core::model::RunSettings;
use mighty_run::codex_approval::{CodexApprovalChannel, CodexHooks, MAXIMUM_PENDING, absolute_path};
use mighty_run::model::StartRunRequest;
use mighty_run::permissions::ToolPermissionRequest;
use mighty_run::plan_mode::{TodoProgressTracker, todos};
use mighty_run::{RunError, providers};
use serde_json::{Value, json};

fn request(resume: Option<&str>) -> StartRunRequest {
    let mut value = StartRunRequest::new("codex-pane", "workspace", "claude", "fixture prompt")
        .with_provider("codex")
        .with_settings(RunSettings { permission_mode: "onRequest".into(), network_access: true, ..RunSettings::default() });
    value.resume_id = resume.map(str::to_string);
    value
}

#[derive(Default)]
struct Lists {
    writes: Vec<String>,
    events: Vec<String>,
    failures: Vec<String>,
    warnings: Vec<String>,
    requests: Vec<ToolPermissionRequest>,
    done: bool,
}

struct Fixture {
    lists: Arc<Mutex<Lists>>,
    channel: CodexApprovalChannel,
}

impl Fixture {
    fn new(resume: Option<&str>) -> Fixture {
        Self::with_request(request(resume))
    }
    fn with_request(start: StartRunRequest) -> Fixture {
        let lists: Arc<Mutex<Lists>> = Arc::default();
        let (w, e, r, wa, f, d) = (lists.clone(), lists.clone(), lists.clone(), lists.clone(), lists.clone(), lists.clone());
        let hooks = CodexHooks {
            write: Arc::new(move |text| w.lock().unwrap().writes.push(text.to_string())),
            consume: Arc::new(move |frame| e.lock().unwrap().events.push(frame.to_string())),
            emit: Arc::new(move |value| r.lock().unwrap().requests.push(value)),
            activity: Arc::new(|_, _| {}),
            warning: Arc::new(move |message| wa.lock().unwrap().warnings.push(message.to_string())),
            fail: Arc::new(move |message| f.lock().unwrap().failures.push(message.to_string())),
            completed: Arc::new(move || d.lock().unwrap().done = true),
        };
        Fixture { channel: CodexApprovalChannel::new(&start, "C:\\work", "fixture prompt", vec![], hooks), lists }
    }
    fn writes(&self) -> Vec<String> {
        self.lists.lock().unwrap().writes.clone()
    }
    fn last(&self) -> Value {
        common::json(self.writes().last().expect("a write"))
    }
    fn requests(&self) -> Vec<ToolPermissionRequest> {
        self.lists.lock().unwrap().requests.clone()
    }
    fn last_request(&self) -> ToolPermissionRequest {
        self.requests().last().expect("a request").clone()
    }
    fn done(&self) -> bool {
        self.lists.lock().unwrap().done
    }
    fn reply(&self, result: Value) {
        let id = self.last()["id"].clone();
        self.channel.receive(&json!({"id": id, "result": result}).to_string());
    }
    fn ready(&self) {
        self.channel.start();
        self.reply(json!({}));
        self.reply(json!({"thread": {"id": "thread-1"}}));
        self.reply(json!({"turn": {"id": "turn-1"}}));
    }
    fn ask(&self, id: i64, thread: &str, turn: &str, kind: &str, decisions: Option<Value>) {
        let mut parameters =
            json!({"threadId": thread, "turnId": turn, "itemId": "item-1", "command": "git fetch origin", "cwd": "C:\\work", "kind": kind});
        if let Some(decisions) = decisions {
            parameters["availableDecisions"] = decisions;
        }
        self.channel.receive(&json!({"id": id, "method": "item/commandExecution/requestApproval", "params": parameters}).to_string());
    }
    fn ask_plain(&self, id: i64) {
        self.ask(id, "thread-1", "turn-1", "command", None);
    }
    fn notice(&self, method: &str, parameters: Value) {
        self.channel.receive(&json!({"method": method, "params": parameters}).to_string());
    }
}

fn computer_request() -> StartRunRequest {
    let mut start = request(None);
    let pane = mighty_core::model::RunSession {
        workspace_id: Some("workspace".into()),
        provider: Some("codex".into()),
        settings: start.settings.clone(),
        ..Default::default()
    };
    let workspace = mighty_core::model::Workspace { id: Some("workspace".into()), ..Default::default() };
    start.local_computer_actions = mighty_run::computer_use::LocalChat::capture(&pane, &workspace, None);
    assert!(start.local_computer_actions.is_some());
    start
}

// Codex app-server 0.177 emits a confirmation with zero fields for an MCP call.
fn computer_approval(id: i32) -> Value {
    json!({"id":id, "method":"mcpServer/elicitation/request","params":{
        "threadId":"thread-1","turnId":"turn-1","serverName":"mighty-terminal","environmentId":null,"mode":"form",
        "_meta":{"codex_approval_kind":"mcp_tool_call","persist":["session","always"], "tool_name":"mighty_computer",
        "tool_params":{"spec":{"action":"chat_read","room":"Example room"}}},
        "message":"Allow this tool?", "requestedSchema":{"type":"object","properties":{}}
    }})
}

#[test]
fn computer_approval_is_an_explicit_one_time_choice_not_an_empty_question() {
    let f = Fixture::with_request(computer_request());
    f.ready();
    let before = f.writes().len();
    f.channel.receive(&computer_approval(12).to_string());
    assert_eq!(f.writes().len(), before, "the CLI must wait for the user");
    let card = f.last_request();
    assert!(card.can_allow && !card.can_answer_questions);
    assert!(card.summary.contains("chat_read") && !card.summary.contains("Example room"));
    assert!(card.input_json.contains("Example room"));
    f.channel.respond(&card.id, true).unwrap();
    assert_eq!(f.last()["id"], 12);
    assert_eq!(f.last()["result"], json!({"action":"accept","content":{}}));
    assert!(f.channel.respond(&card.id, true).is_err());
    let mut web = computer_approval(13);
    web["params"]["_meta"]["tool_name"] = json!("mighty_browser_research");
    web["params"]["_meta"]["tool_params"] = json!({"spec":{"url":"https://example.org/"}});
    f.channel.receive(&web.to_string());
    let next = f.last_request();
    assert_ne!(card.id, next.id);
    assert!(next.input_json.contains("example.org"));
    f.channel.respond(&next.id, false).unwrap();
    assert_eq!(f.last()["result"]["action"], "decline");
    assert!(f.last()["result"]["content"].is_null());
    assert!(f.channel.respond(&next.id, true).is_err());
}

#[test]
fn web_test_approval_shows_one_exact_plan_in_the_selected_chat() {
    use mighty_run::computer_use::ComputerTarget;
    let mut start = computer_request();
    start.local_computer_actions.as_mut().unwrap().target = Some(ComputerTarget::WebTest("http://localhost:5173/inbox".into()));
    let f = Fixture::with_request(start);
    f.ready();
    let frame = |id, url: &str, steps: Value| {
        let mut frame = computer_approval(id);
        frame["params"]["_meta"]["tool_name"] = json!("mighty_web_test");
        frame["params"]["_meta"]["tool_params"]["spec"] = json!({"url":url,"steps":steps});
        frame
    };
    let steps = json!([{"action":"fill","label":"Find","value":"Sample"}, {"action":"expectText","text":"Result"}]);
    for (id, url, plan) in [
        (30, "http://localhost:5174/inbox", steps.clone()),
        (31, "http://localhost:5173/other", steps.clone()),
        (32, "https://example.org/", steps.clone()),
        (33, "http://localhost:5173/inbox", json!([{"action":"run","command":"noop"}])),
    ] {
        f.channel.receive(&frame(id, url, plan).to_string());
        assert!(f.requests().is_empty());
        assert_eq!(f.last()["result"]["action"], "decline");
    }
    f.channel.receive(&frame(34, "http://localhost:5173/inbox", steps).to_string());
    let card = f.last_request();
    assert!(card.can_allow && !card.can_answer_questions);
    assert!(card.summary.contains("mighty_web_test") && !card.summary.contains("Sample"));
    assert!(card.input_json.contains("Sample") && card.input_json.contains("expectText"));
    f.channel.respond(&card.id, true).unwrap();
    assert_eq!(f.last()["result"], json!({"action":"accept","content":{}}));
    assert!(f.channel.respond(&card.id, true).is_err());
}

/// MC-416: reading the tab the person shared is asked in an interactive local chat only: never in an unattended run (loop, bot,
/// schedule, trigger), never in an adopted one, and not in a chat started for one page, app or room.
#[test]
fn shared_tab_approval_is_for_an_interactive_chat_only() {
    use mighty_run::computer_use::ComputerTarget;
    let frame = |id, spec: Value| {
        let mut frame = computer_approval(id);
        frame["params"]["_meta"]["tool_name"] = json!("mighty_browser_shared_tab");
        frame["params"]["_meta"]["tool_params"]["spec"] = spec;
        frame
    };
    let f = Fixture::with_request(computer_request());
    f.ready();
    f.channel.receive(&frame(60, json!({"query":"release"})).to_string());
    let card = f.last_request();
    assert!(card.can_allow && card.summary.contains("mighty_browser_shared_tab") && !card.summary.contains("release"));
    f.channel.respond(&card.id, true).unwrap();
    assert_eq!(f.last()["result"], json!({"action":"accept","content":{}}));
    f.channel.receive(&frame(61, json!({"url":"https://example.org/"})).to_string());
    assert_eq!(f.last()["result"]["action"], "decline", "no address: the tab is the one the person shared");

    let mut selected = computer_request();
    selected.local_computer_actions.as_mut().unwrap().target = Some(ComputerTarget::Web("https://example.org/".into()));
    for start in [
        StartRunRequest { unattended: true, ..computer_request() },
        StartRunRequest { adopted: true, ..computer_request() },
        request(None),
        selected,
    ] {
        let f = Fixture::with_request(start);
        f.ready();
        f.channel.receive(&frame(62, json!({})).to_string());
        assert!(f.requests().is_empty());
        assert_eq!(f.last()["result"]["action"], "decline");
    }
}

#[test]
fn computer_approval_checks_the_selected_room_before_showing_allow() {
    use mighty_run::computer_use::ComputerTarget;
    let mut start = computer_request();
    start.local_computer_actions.as_mut().unwrap().target = Some(ComputerTarget::KakaoTalk("Selected".into()));
    let f = Fixture::with_request(start);
    f.ready();
    for (id, tool, spec) in [
        (45, "mighty_computer", json!({"action":"chat_read","room":"Other"})),
        (46, "mighty_computer", json!({"action":"read","app":"calculator"})),
        (47, "mighty_browser_research", json!({"url":"https://example.org/"})),
        (48, "mighty_computer", json!({"action":"unknown","room":"Selected"})),
        (49, "mighty_computer", json!({"action":"chat_read","room":"Selected","limit":100})),
    ] {
        let mut frame = computer_approval(id);
        frame["params"]["_meta"]["tool_name"] = json!(tool);
        frame["params"]["_meta"]["tool_params"]["spec"] = spec;
        f.channel.receive(&frame.to_string());
        assert!(f.requests().is_empty());
        assert_eq!(f.last()["result"]["action"], "decline");
    }
    for (id, spec) in [(50, json!({"action":"apps"})), (51, json!({"action":"chat_read","room":"Selected"}))] {
        let mut frame = computer_approval(id);
        frame["params"]["_meta"]["tool_params"]["spec"] = spec;
        f.channel.receive(&frame.to_string());
        let card = f.last_request();
        assert!(card.can_allow && card.state == "pending");
        f.channel.respond(&card.id, false).unwrap();
        assert_eq!(f.last()["id"], id);
    }
}

#[test]
fn computer_approval_never_survives_a_run_or_accepts_other_empty_forms() {
    for start in
        [request(None), StartRunRequest { unattended: true, ..computer_request() }, StartRunRequest { adopted: true, ..computer_request() }]
    {
        let f = Fixture::with_request(start);
        f.ready();
        f.channel.receive(&computer_approval(5).to_string());
        assert!(f.requests().is_empty());
        assert_eq!(f.last()["result"]["action"], "decline");
    }
    let f = Fixture::with_request(computer_request());
    f.ready();
    for (i, (path, bad)) in [
        ("/turnId", Value::Null),
        ("/serverName", json!("other")),
        ("/environmentId", json!("remote")),
        ("/mode", json!("url")),
        ("/_meta/tool_name", json!("run_in_terminal")),
        ("/_meta/codex_approval_kind", json!("unknown")),
        ("/_meta/tool_params", json!({"spec":{},"extra":"other"})),
        ("/_meta/tool_params/spec", json!({"action":"type","text":"z".repeat(70_000)})),
        ("/requestedSchema/properties", json!({"danger":{"type":"string"}})),
    ]
    .into_iter()
    .enumerate()
    {
        let mut frame = computer_approval(i as i32 + 20);
        *frame["params"].pointer_mut(path).unwrap() = bad;
        f.channel.receive(&frame.to_string());
        assert_eq!(f.last()["result"]["action"], "decline", "{path}");
        assert!(f.requests().is_empty(), "{path}");
    }
    f.channel.receive(&computer_approval(44).to_string());
    let card = f.last_request();
    let kept = f.channel.kept(500_000);
    assert!(!kept.to_string().contains("Example room"));
    assert_eq!(f.last()["result"]["action"], "decline");
    assert!(f.channel.respond(&card.id, true).is_err());
}

/// `Reject`: stale or unsupported consent is refused as an `InvalidOperationException`.
fn rejected(result: mighty_run::Result<()>) -> bool {
    matches!(result, Err(RunError::State(_)))
}

/// CodexApprovalVerification.cs:28 `SettingsAndHandshake`.
#[test]
fn settings_and_handshake() {
    common::korean();
    let request = request(None).validate().unwrap();
    assert!(
        providers::normalize_settings("codex", request.settings.as_ref()) == request.settings(),
        "onRequest and network setting must survive restore"
    );
    assert!(
        !providers::capabilities("codex", Some("0.153.3")).permission_modes.iter().any(|m| m == "onRequest")
            && !providers::capabilities("codex", Some("0.153.4-preview")).permission_modes.iter().any(|m| m == "onRequest"),
        "old/prerelease CLIs do not advertise approval support"
    );
    assert!(
        providers::capabilities("codex", Some("0.153.4")).permission_modes.iter().any(|m| m == "onRequest"),
        "stable supported CLI advertises approvals"
    );
    assert!(providers::permission_modes("codex", false).contains(&"onRequest"), "Codex menu advertises approvals");
    for provider in ["claude", "gemini"] {
        let mut other = request.clone();
        other.provider = provider.into();
        assert!(matches!(other.validate(), Err(RunError::Invalid(_))), "Only Codex accepts onRequest");
    }
    let arguments = providers::arguments(&request, "unused", None).unwrap();
    let has = |value: &str| arguments.iter().any(|a| a == value);
    assert!(has("app-server") && has("stdio://") && !has("exec") && !has("-"), "approval runs use app-server, not exec");
    assert!(
        has("approval_policy=\"on-request\"") && has("sandbox_mode=\"workspace-write\""),
        "workspace sandbox and approval policy are explicit"
    );
    let manual = providers::arguments(&request.clone().with_settings(RunSettings::default()), "unused", None).unwrap();
    assert!(manual.iter().any(|a| a == "approval_policy=\"never\""), "manual retains its previous boundary");
    let fixture = Fixture::new(None);
    fixture.channel.start();
    fixture.channel.start();
    assert!(fixture.writes().len() == 1 && fixture.last()["method"] == "initialize", "start writes one handshake only");
    fixture.reply(json!({}));
    assert_eq!(fixture.last()["method"], "thread/start", "thread starts after initialization");
    fixture.reply(json!({"thread": {"id": "thread-1"}}));
    let turn = fixture.last()["params"].clone();
    assert!(turn["approvalPolicy"] == "on-request" && turn["approvalsReviewer"] == "user", "the user remains approval reviewer");
    assert_eq!(turn["sandboxPolicy"]["networkAccess"], true, "network permission reaches the actual turn");
    assert_eq!(turn["sandboxPolicy"]["writableRoots"][0], "C:\\work", "the only writable root is the current workspace");
    fixture.reply(json!({"turn": {"id": "turn-1"}}));
    assert!(fixture.channel.initialized() && !fixture.done(), "initialization is not completion");
}

/// CodexApprovalVerification.cs:62 `ApprovalScopeAndOnceOnly`.
#[test]
fn approval_scope_and_once_only() {
    common::korean();
    let f = Fixture::new(None);
    f.ready();
    f.ask(1, "other", "turn-1", "command", None);
    assert!(f.requests().is_empty() && f.last().get("error").is_some(), "cross-thread approval is rejected");
    f.ask(2, "thread-1", "old-turn", "command", None);
    assert!(f.requests().is_empty(), "stale turn is rejected");
    f.ask(3, "thread-1", "turn-1", "command", Some(json!(["accept", "decline", "acceptForSession"])));
    let requests = f.requests();
    assert_eq!(requests.len(), 1);
    let ask = requests[0].clone();
    assert!(ask.can_allow && ask.input_json.contains("git fetch origin"), "the complete command is displayed before consent");
    f.channel.respond(&ask.id, true).unwrap();
    assert_eq!(f.last()["result"]["decision"], "accept", "allow grants only this call");
    assert!(rejected(f.channel.respond(&ask.id, true)), "Stale or unsupported consent was accepted.");
    f.ask(4, "thread-1", "turn-1", "network", None);
    assert!(!f.last_request().can_allow, "network bundles cannot become one-time command grants");
    assert!(rejected(f.channel.respond(&f.last_request().id, true)), "Stale or unsupported consent was accepted.");
    f.channel.respond(&f.last_request().id, false).unwrap();
    f.ask(5, "thread-1", "turn-1", "command", Some(json!(["acceptForSession", "decline"])));
    assert!(!f.last_request().can_allow, "session grant is never treated as accept");
    f.channel.cancel_all();
    assert!(rejected(f.channel.respond(&f.last_request().id, true)), "Stale or unsupported consent was accepted.");
}

/// CodexApprovalVerification.cs:80 `FileChangesRequireCompleteDiff`.
#[test]
fn file_changes_require_complete_diff() {
    common::korean();
    let f = Fixture::new(None);
    f.ready();
    f.notice(
        "item/started",
        json!({"threadId": "thread-1", "turnId": "turn-1", "item": {"id": "file-1", "type": "fileChange", "changes": [{"path": "C:\\work\\hello.txt", "diff": "+hello", "kind": {"type": "add"}}]}}),
    );
    let ask = |id: i64, grant_root: Option<&str>| {
        let mut parameters = json!({"threadId": "thread-1", "turnId": "turn-1", "itemId": "file-1"});
        if let Some(root) = grant_root {
            parameters["grantRoot"] = json!(root);
        }
        f.channel.receive(&json!({"id": id, "method": "item/fileChange/requestApproval", "params": parameters}).to_string());
    };
    ask(1, None);
    assert!(f.last_request().can_allow && f.last_request().input_json.contains("hello"), "the exact previously observed diff is displayed");
    f.channel.respond(&f.last_request().id, true).unwrap();
    ask(2, Some("C:\\"));
    assert!(!f.last_request().can_allow, "grantRoot cannot grant lasting directory access");
    f.notice(
        "item/completed",
        json!({"threadId": "thread-1", "turnId": "turn-1", "item": {"id": "file-1", "type": "fileChange", "changes": []}}),
    );
    assert_eq!(f.last_request().state, "cancelled", "completed items cancel stale approvals");
    ask(3, None);
    assert!(!f.last_request().can_allow, "a missing diff cannot be approved");
}

/// CodexApprovalVerification.cs:96 `CancellationMalformedAndBounds`.
#[test]
fn cancellation_malformed_and_bounds() {
    common::korean();
    let f = Fixture::new(None);
    f.ready();
    f.ask_plain(1);
    f.notice("serverRequest/resolved", json!({"threadId": "thread-1", "requestId": 1}));
    assert_eq!(f.last_request().state, "cancelled", "server resolution removes the pending question");
    f.ask_plain(1);
    assert!(f.channel.failed(), "duplicate ids fail closed");
    let eof = Fixture::new(None);
    eof.ready();
    eof.channel.flush();
    assert!(eof.channel.failed() && !eof.done(), "EOF is not success");
    let timeout = Fixture::new(None);
    timeout.channel.start();
    timeout.channel.initialization_timed_out();
    assert!(timeout.channel.failed(), "handshake timeout fails closed");
    let bad = Fixture::new(None);
    bad.channel.receive("[]");
    assert!(bad.channel.failed(), "malformed envelope fails closed");
    let resume = Fixture::new(Some("expected-thread"));
    resume.channel.start();
    resume.reply(json!({}));
    resume.reply(json!({"thread": {"id": "other-thread"}}));
    assert!(resume.channel.failed(), "resume cannot silently choose another thread");
    let many = Fixture::new(None);
    many.ready();
    for id in 1..=17 {
        many.ask_plain(id);
    }
    assert!(many.requests().len() == MAXIMUM_PENDING && many.last()["result"]["decision"] == "decline", "pending approvals are bounded");
    assert!(
        absolute_path(Some("C:\\work")) && !absolute_path(Some("C:work")),
        "drive-relative paths are not full command working directories"
    );
}

/// CodexApprovalVerification.cs:112 `CompletionAndLegacyEvents`.
#[test]
fn completion_and_legacy_events() {
    common::korean();
    let f = Fixture::new(None);
    f.ready();
    let events = || f.lists.lock().unwrap().events.clone();
    f.notice(
        "item/completed",
        json!({"threadId": "thread-1", "turnId": "turn-1", "item": {"id": "msg", "type": "agentMessage", "text": "result"}}),
    );
    assert!(
        events().iter().any(|e| e.contains("agent_message") && e.contains("result")),
        "agent message reaches the existing transcript parser"
    );
    f.notice(
        "item/started",
        json!({"threadId": "thread-1", "turnId": "turn-1", "item": {"id": "spawn", "type": "collabAgentToolCall", "tool": "spawnAgent", "senderThreadId": "thread-1", "receiverThreadIds": ["child"], "status": "inProgress"}}),
    );
    assert!(
        events().iter().any(|e| e.contains("spawn_agent") && e.contains("receiver_thread_ids")),
        "graph receives normalized collaboration items"
    );
    f.notice(
        "thread/tokenUsage/updated",
        json!({"threadId": "thread-1", "turnId": "turn-1", "tokenUsage": {"last": {"inputTokens": 12, "outputTokens": 4}}}),
    );
    // The active step need not be the first unfinished one.
    f.notice(
        "turn/plan/updated",
        json!({"threadId": "thread-1", "turnId": "turn-1", "plan": [{"step": "Implement", "status": "completed"}, {"step": "Deploy", "status": "pending"}, {"step": "Build", "status": "inProgress"}]}),
    );
    f.notice(
        "turn/plan/updated",
        json!({"threadId": "thread-1", "turnId": "other", "plan": [{"step": "Not this turn", "status": "pending"}]}),
    );
    let mut tracker = TodoProgressTracker::new(None);
    let mut progress = None;
    for event in events() {
        if let Some(changed) = tracker.consume(&common::json(&event)) {
            progress = Some(changed);
        }
    }
    let progress = progress.expect("a checklist");
    assert!(
        todos::total(&progress) == 3 && todos::completed(&progress) == 1 && todos::current_text(&progress).as_deref() == Some("Build"),
        "the turn's plan becomes the pane's checklist; another turn's plan is ignored"
    );
    f.notice("turn/completed", json!({"threadId": "thread-1", "turn": {"id": "other", "status": "completed"}}));
    assert!(!f.done(), "another turn cannot complete this run");
    f.notice("turn/completed", json!({"threadId": "thread-1", "turn": {"id": "turn-1", "status": "completed"}}));
    f.channel.flush();
    assert!(f.done() && f.channel.turn_completed() && !f.channel.failed(), "a matching completed turn settles cleanly");
    assert!(
        events().iter().any(|e| e.contains("turn.completed") && e.contains("\"input_tokens\":12") && e.contains("\"output_tokens\":4")),
        "the turn's usage rides on turn.completed"
    );
}

/// CodexApprovalVerification.cs:139 `ActualRunManagerProtocol`.
#[tokio::test(flavor = "multi_thread")]
async fn actual_run_manager_protocol() {
    use std::sync::{OnceLock, Weak};

    use mighty_core::model::Workspace;
    use mighty_run::model::RunEvent;
    use mighty_run::{RunManager, RunManagerOptions};

    common::korean();
    let directory = common::temp("codex-approval");
    let workspace =
        Workspace { id: Some("workspace".into()), path: Some(directory.to_string_lossy().into_owned()), ..Workspace::default() };
    let catalog = common::fake_catalog(&["--codex-approval-fixture", "--ask-card"]);
    let resolved = workspace.clone();
    let resolve: mighty_run::manager::ResolveWorkspace = Arc::new(move |_| {
        let workspace = resolved.clone();
        Box::pin(async move { Ok(workspace) })
    });
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let requests: Arc<Mutex<Vec<ToolPermissionRequest>>> = Arc::default();
    let cell: Arc<OnceLock<Weak<RunManager>>> = Arc::default();
    let list = events.clone();
    let mut options = RunManagerOptions::new("unused", resolve.clone(), Arc::new(move |event| list.lock().unwrap().push(event)));
    let (seen, answer) = (requests.clone(), cell.clone());
    options.permission_requested = Some(Arc::new(move |value: ToolPermissionRequest| {
        seen.lock().unwrap().push(value.clone());
        if value.state == "pending" {
            let manager = answer.get().and_then(Weak::upgrade).expect("the manager");
            if value.can_answer_questions {
                manager
                    .answer_questionnaire(
                        "codex-pane",
                        &value.id,
                        &indexmap::IndexMap::from([("Which?".into(), UserQuestionAnswer::new(&[], Some("Preview")))]),
                    )
                    .unwrap();
            } else {
                manager.respond_to_tool_permission("codex-pane", &value.id, true).unwrap();
            }
        }
    }));
    let manager = Arc::new(RunManager::new(catalog.clone(), options));
    cell.set(Arc::downgrade(&manager)).ok();
    manager.start(request(None)).await.unwrap();
    let ended = || {
        events
            .lock()
            .unwrap()
            .iter()
            .find(|e| e.kind == "status" && matches!(e.status.as_deref(), Some("completed" | "error" | "stopped")))
            .and_then(|e| e.status.clone())
    };
    common::until(|| ended().is_some(), 15000, "the approval run ends").await;
    manager.dispose().await;
    let all = events.lock().unwrap().clone();
    let texts: Vec<String> = all.iter().filter_map(|e| e.entry.as_ref().and_then(|l| l.text.clone())).collect();
    assert_eq!(ended().as_deref(), Some("completed"), "real child app-server exchange must complete: {}", texts.join(" / "));
    assert!(requests.lock().unwrap().iter().any(|r| r.state == "answered"));
    assert!(requests.lock().unwrap().iter().any(|r| r.state == "allowed"), "RunManager routes the UI decision to the active Codex channel");
    assert!(
        all.iter().any(|e| e.kind == "resume" && e.resume_id.as_deref() == Some("thread-1")),
        "thread resume identity reaches DesktopService"
    );
    assert!(texts.iter().any(|t| t == "fixture complete"), "agent message reaches the final transcript");
    let headless = RunManager::new(catalog, RunManagerOptions::new("unused", resolve, Arc::new(|_| {})));
    assert!(matches!(headless.start(request(None)).await, Err(RunError::State(_))), "Stale or unsupported consent was accepted.");
    headless.dispose().await;
    common::remove_when_free(&directory).await;
}

use mighty_run::questionnaire::UserQuestionAnswer;
fn ask_input(f: &Fixture, id: i32) {
    f.channel.receive(
        &json!({"id":id,"method":"item/tool/requestUserInput","params":{
            "threadId":"thread-1","turnId":"turn-1","itemId":"input-1","isBlocking":true,
            "questions":[{"id":"which","header":"Release","question":"Version?","isSecret":false,"isOther":false,
                "options":[{"label":"Preview","description":"Private"},{"label":"Stable","description":"Public"}]},
                {"id":"name","header":"Name","question":"Title?","options":null}]
        }})
        .to_string(),
    );
}

#[test]
fn codex_questions_survive_resume_and_answers_are_bound_to_the_original_keys() {
    let f = Fixture::new(None);
    f.ready();
    ask_input(&f, 50);
    let req = f.last_request();
    assert!(req.can_answer_questions && !req.can_allow);
    assert_eq!(req.tool_name, "AskUserQuestion");
    assert!(f.channel.respond(&req.id, true).is_err());
    let resumed = Fixture::new(None);
    resumed.channel.restore(&f.channel.kept(65536));
    let id = resumed.last_request().id;
    assert!(resumed.channel.answer_questions(&id, &Default::default()).is_err());
    let mut answers = indexmap::IndexMap::from([
        ("Title?".into(), UserQuestionAnswer::new(&[], Some("My app"))),
        ("Version?".into(), UserQuestionAnswer::new(&[], Some("invented"))),
    ]);
    assert!(resumed.channel.answer_questions(&id, &answers).is_err());
    assert!(resumed.writes().is_empty());
    answers.insert("Version?".into(), UserQuestionAnswer::new(&["Stable"], None));
    resumed.channel.answer_questions(&id, &answers).unwrap();
    assert_eq!(resumed.last(), json!({"id":50,"result":{"answers":{"which":{"answers":["Stable"]},"name":{"answers":["My app"]}}}}));
    assert_eq!(resumed.last_request().state, "answered");
    assert!(resumed.channel.answer_questions(&id, &answers).is_err());
}

#[test]
fn codex_questions_decline_resolve_or_expire_without_consent() {
    let f = Fixture::new(None);
    f.ready();
    ask_input(&f, 51);
    f.channel.respond(&f.last_request().id, false).unwrap();
    assert_eq!(f.last()["result"], json!({"answers":{}}));
    ask_input(&f, 52);
    f.notice("serverRequest/resolved", json!({"threadId":"thread-1","requestId":52}));
    assert_eq!(f.last_request().state, "cancelled");
    ask_input(&f, 53);
    f.channel.kept(0);
    assert_eq!(f.last(), json!({"id":53,"result":{"answers":{}}}));
    let count = f.requests().len();
    for (id, turn, secret) in [(54, "turn-1", true), (55, "old", false)] {
        f.channel.receive(&json!({"id":id,"method":"item/tool/requestUserInput","params":{"threadId":"thread-1","turnId":turn,"itemId":"item","questions":[{"id":"q","question":"Secret?","isSecret":secret}]}}).to_string());
    }
    assert_eq!(f.requests().len(), count);
}

#[test]
fn codex_mcp_forms_keep_typed_values_and_decline_unknown_modes() {
    let f = Fixture::new(None);
    f.ready();
    for (id, mode) in [(56, "url"), (57, "form")] {
        f.channel.receive(&json!({"id":id,"method":"mcpServer/elicitation/request","params":{
            "threadId":"thread-1","turnId":"turn-1","serverName":"example","mode":mode,"message":"Pick",
            "requestedSchema":{"type":"object","properties":{"channel":{"type":"string","enum":["stable","preview"],"enumNames":["Stable","Preview"]}}}
        }}).to_string());
        if id == 56 {
            assert_eq!(f.last()["result"]["action"], "decline");
            assert!(f.requests().is_empty());
        }
    }
    let id = f.last_request().id;
    f.channel.answer_questions(&id, &indexmap::IndexMap::from([("Pick".into(), UserQuestionAnswer::new(&["Stable"], None))])).unwrap();
    assert_eq!(f.last()["result"], json!({"action":"accept","content":{"channel":"stable"},"_meta":null}));
}

#[test]
fn final_message_can_start_a_followup_only_on_an_explicit_answer() {
    for answer in [true, false] {
        let f = Fixture::new(None);
        f.ready();
        f.notice("item/completed", json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","id":"a1","text":"","questions":[{"title":"Continue?","options":["Yes","No"]}]}}));
        let id = f.last_request().id;
        f.notice("turn/completed", json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}));
        assert!(!f.channel.turn_completed());
        assert!(f.channel.respond(&id, true).is_err());
        if answer {
            f.channel
                .answer_questions(&id, &indexmap::IndexMap::from([("Continue?".into(), UserQuestionAnswer::new(&["No"], None))]))
                .unwrap();
            let sent = f.last();
            assert_eq!(sent["method"], "turn/start");
            assert_eq!(sent["params"]["input"][0]["text"], "Continue?\nNo");
            assert_eq!(sent["params"]["approvalPolicy"], "on-request");
            assert_eq!(sent["params"]["threadId"], "thread-1");
        } else {
            f.channel.respond(&id, false).unwrap();
            assert!(f.channel.turn_completed());
        }
    }
}

#[test]
fn partial_message_sends_only_explicit_answers() {
    let f = Fixture::new(None);
    f.ready();
    f.notice(
        "item/completed",
        json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","id":"a1",
        "text":"","questions":[{"title":"Skip?"},{"title":"Continue?","options":["Yes","No"]}]}}),
    );
    let card = f.last_request();
    assert!(card.input_json.contains("allowPartial"));
    assert!(f.channel.answer_questions(&card.id, &indexmap::IndexMap::new()).is_err());
    let reply = |name: &str| indexmap::IndexMap::from([(name.into(), UserQuestionAnswer::new(&["No"], None))]);
    assert!(f.channel.answer_questions(&card.id, &reply("Unknown")).is_err());
    f.channel.answer_questions(&card.id, &reply("Continue?")).unwrap();
    assert_eq!(f.last()["params"]["input"][0]["text"], "Continue?\nNo");
}

#[test]
fn async_agent_questions_steer_only_the_current_turn() {
    let f = Fixture::new(None);
    f.ready();
    f.notice(
        "item/completed",
        json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","id":"a1",
        "text":"","questions":[{"title":"Continue?","options":["Yes","No"]}]}}),
    );
    let id = f.last_request().id;
    f.channel.answer_questions(&id, &indexmap::IndexMap::from([("Continue?".into(), UserQuestionAnswer::new(&["No"], None))])).unwrap();
    let sent = f.last();
    assert_eq!(sent["method"], "turn/steer");
    assert_eq!(sent["params"]["expectedTurnId"], "turn-1");
    assert_eq!(sent["params"]["input"][0]["text"], "Continue?\nNo");
    assert!(sent["params"].get("approvalPolicy").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn unattended_exec_questions_wait_for_a_person_and_can_be_cancelled() {
    let folder = tempfile::TempDir::with_prefix("mighty-run-test-codex-user-question-").unwrap();
    let (manager, rx) = held_exec_manager(folder.path(), true).await;
    // Even a failed assertion must let the held CLI exit before its working folder is removed.
    let checked = tokio::spawn(check_unattended_questions(manager.clone(), rx)).await;
    manager.dispose().await;
    if let Err(error) = checked {
        std::panic::resume_unwind(error.into_panic());
    }
}

async fn check_unattended_questions(
    manager: Arc<mighty_run::RunManager>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<ToolPermissionRequest>,
) {
    let ask = || {
        let m = manager.clone();
        tokio::spawn(async move { m.ask_user("exec-pane", &json!({"questions":[{"title":"Ship?","options":["Preview","Wait"]}]})).await })
    };
    let wait = ask();
    let first = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    assert!(first.can_answer_questions && !first.can_allow);
    assert!(!wait.is_finished());
    assert!(manager.respond_to_tool_permission("exec-pane", &first.id, true).is_err());
    assert!(manager.ask_user("exec-pane", &json!({"requestId":"stale"})).await.is_err());
    let spec = json!({"requestId":first.id});
    let mut poll = std::pin::pin!(manager.ask_user("exec-pane", &spec));
    assert!(tokio::time::timeout(std::time::Duration::from_millis(5), &mut poll).await.is_err());
    manager
        .answer_questionnaire(
            "exec-pane",
            &first.id,
            &indexmap::IndexMap::from([("Ship?".into(), UserQuestionAnswer::new(&["Wait"], None))]),
        )
        .unwrap();
    assert_eq!(poll.await.unwrap()["answers"][0]["answer"], "Wait");
    assert_eq!(wait.await.unwrap().unwrap(), json!({"status":"answered","answers":[{"title":"Ship?","answer":"Wait"}]}));
    assert_eq!(rx.recv().await.unwrap().state, "answered");
    let wait = ask();
    let second = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    manager.respond_to_tool_permission("exec-pane", &second.id, false).unwrap();
    assert_eq!(wait.await.unwrap().unwrap()["status"], "cancelled");
    assert!(manager.ask_user("exec-pane", &json!({"requestId":second.id})).await.is_err());
    assert_eq!(rx.recv().await.unwrap().state, "cancelled");
    let interrupted = ask();
    let third = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    interrupted.abort();
    let _ = interrupted.await;
    manager
        .answer_questionnaire(
            "exec-pane",
            &third.id,
            &indexmap::IndexMap::from([("Ship?".into(), UserQuestionAnswer::new(&[], Some("Later")))]),
        )
        .unwrap();
    let resumed = manager.ask_user("exec-pane", &json!({"requestId":third.id})).await.unwrap();
    assert_eq!(resumed["answers"][0]["answer"], "Later");
    assert_eq!(rx.recv().await.unwrap().state, "answered");
    let stopped = ask();
    let last = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    manager.stop("exec-pane").await.unwrap();
    let result = stopped.await.unwrap();
    assert!(result.is_err() || result.unwrap()["status"] == "cancelled");
    assert!(manager.respond_to_tool_permission("exec-pane", &last.id, true).is_err());
}

// MC-347 review: Codex frames and ask_user calls the first version refused or mishandled.

/// Codex 0.177's schema: `McpServerElicitationRequestParams.turnId: string | null`.
#[test]
fn a_form_without_a_turn_id_still_gets_a_card() {
    let f = Fixture::new(None);
    f.ready();
    f.channel.receive(
        &json!({"id":70,"method":"mcpServer/elicitation/request","params":{
            "threadId":"thread-1","turnId":null,"serverName":"example","environmentId":null,"mode":"form","_meta":null,"message":"Pick",
            "requestedSchema":{"type":"object","properties":{"channel":{"type":"string","enum":["stable","preview"]}}}
        }})
        .to_string(),
    );
    assert_eq!(f.requests().len(), 1, "a form elicitation without a correlated turn should still reach the card");
}

#[test]
fn a_form_field_named_password_is_refused() {
    let f = Fixture::new(None);
    f.ready();
    f.channel.receive(&json!({"id":71,"method":"mcpServer/elicitation/request","params":{
        "threadId":"thread-1","turnId":"turn-1","serverName":"example","mode":"form","_meta":null,"message":"Sign in",
        "requestedSchema":{"type":"object","properties":{"password":{"type":"string","title":"Password","description":"Your account password"}}}
    }}).to_string());
    if let Some(card) = f.requests().last() {
        f.channel
            .answer_questions(
                &card.id,
                &indexmap::IndexMap::from([("Your account password".into(), UserQuestionAnswer::new(&[], Some("hunter2")))]),
            )
            .unwrap();
    }
    assert!(f.requests().is_empty(), "a password field must be refused");
}

async fn held_exec_manager(
    dir: &std::path::Path,
    unattended: bool,
) -> (Arc<mighty_run::RunManager>, tokio::sync::mpsc::UnboundedReceiver<ToolPermissionRequest>) {
    use mighty_core::model::Workspace;
    use mighty_run::{RunManager, RunManagerOptions};
    common::korean();
    let record = dir.join("fake").to_string_lossy().into_owned();
    let catalog = common::fake_catalog(&["--fake-cli", "codex", &record, "--hold-run"]);
    let workspace = Workspace { id: Some("workspace".into()), path: Some(dir.to_string_lossy().into_owned()), ..Workspace::default() };
    let mut options = RunManagerOptions::new(
        "",
        Arc::new(move |_| {
            let ws = workspace.clone();
            Box::pin(async move { Ok(ws) })
        }),
        Arc::new(|_| {}),
    );
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    options.permission_requested = Some(Arc::new(move |value| {
        let _ = tx.send(value);
    }));
    let manager = Arc::new(RunManager::new(catalog, options));
    let mut req = StartRunRequest::new("exec-pane", "workspace", "claude", "run")
        .with_provider("codex")
        .with_settings(RunSettings { permission_mode: "fullAccess".into(), ..RunSettings::default() });
    req.unattended = unattended;
    manager.start(req).await.unwrap();
    (manager, rx)
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_user_with_a_null_request_id_opens_the_card() {
    let folder = tempfile::TempDir::with_prefix("mighty-run-test-ask-user-null-request-").unwrap();
    let (manager, mut rx) = held_exec_manager(folder.path(), false).await;
    let m = manager.clone();
    let wait = tokio::spawn(async move {
        m.ask_user("exec-pane", &json!({"questions":[{"title":"Ship?","options":["Preview","Wait"]}],"requestId":null})).await
    });
    let card = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await;
    wait.abort();
    let _ = wait.await;
    manager.dispose().await;
    assert!(card.is_ok(), "an optional requestId sent as null opens the card");
}

#[test]
fn malformed_question_frames_never_panic() {
    let f = Fixture::new(None);
    f.ready();
    let base = |questions: Value| json!({"threadId":"thread-1","turnId":"turn-1","itemId":"i1","questions":questions});
    let bad = [
        json!("x"),
        json!(5),
        json!(null),
        json!({}),
        json!([]),
        json!(["q"]),
        json!([null]),
        json!([{"id":1,"question":"Q?"}]),
        json!([{"id":"a","question":"Q?","options":"x"}]),
        json!([{"id":"a","question":"Q?","options":[1,2]}]),
        json!([{"id":"a","question":"Q?","options":[{"label":null}]}]),
        json!([{"id":"a","question":5}]),
        json!([{"id":"a","question":"Q?","isOther":"yes","options":[{"label":"A","description":"d"}]}]),
        json!([{"id":"a","question":"Q?"},{"id":"a","question":"R?"}]),
        json!([{"id":"","question":"Q?"}]),
        json!([{"id":"a","question":"Q?","header":7}]),
    ];
    let mut id = 100;
    for q in bad {
        id += 1;
        f.channel.receive(&json!({"id":id,"method":"item/tool/requestUserInput","params":base(q.clone())}).to_string());
        id += 1;
        f.notice(
            "item/completed",
            json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","id":format!("m{id}"),"text":"","questions":q}}),
        );
    }
    for item in [
        json!("s"),
        json!(1),
        json!([1]),
        json!({"type":"agentMessage","questions":[{"title":"T"}]}),
        json!({"type":"agentMessage","id":5,"questions":[{"title":"T"}]}),
    ] {
        f.notice("item/completed", json!({"threadId":"thread-1","turnId":"turn-1","item":item}));
    }
    for params in [
        json!({"threadId":"thread-1","turnId":"turn-1","mode":"form","requestedSchema":"x"}),
        json!({"threadId":"thread-1","turnId":"turn-1","mode":5}),
        json!({"threadId":"thread-1","turnId":"turn-1","mode":"form","requestedSchema":{"properties":{"a":"x"}}}),
        json!({"threadId":"thread-1","turnId":"turn-1","mode":"form","requestedSchema":{"properties":{"a":{"type":"number"}}}}),
    ] {
        id += 1;
        f.channel.receive(&json!({"id":id,"method":"mcpServer/elicitation/request","params":params}).to_string());
    }
    // A kept message card replays without its prose, once, and is answered by a steer.
    f.notice("item/completed", json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","id":"keep","text":"secret prose","questions":[{"title":"Go?","options":["Yes"]}]}}));
    let kept = f.channel.kept(65536);
    let resumed = Fixture::new(None);
    let mut doctored = kept.clone();
    doctored["requests"].as_array_mut().unwrap().push(json!(r#"{"method":"item/completed","params":"x"}"#));
    doctored["requests"]
        .as_array_mut()
        .unwrap()
        .push(json!(r#"{"method":"item/completed","params":{"threadId":"thread-1","turnId":"turn-1","item":"x"}}"#));
    doctored["requests"].as_array_mut().unwrap().push(json!(r#"[1]"#));
    resumed.channel.restore(&doctored);
    let cards: Vec<_> = resumed.requests().into_iter().filter(|c| c.summary == "Go?").collect();
    assert_eq!(cards.len(), 1);
    resumed
        .channel
        .answer_questions(&cards[0].id, &indexmap::IndexMap::from([("Go?".into(), UserQuestionAnswer::new(&["Yes"], None))]))
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn computer_turn_is_bound_to_one_local_request_and_the_persons_reply() {
    use mighty_core::model::{AppSnapshot, RunSession, Workspace};
    use mighty_run::computer_use::{ComputerTarget, LocalChat};
    use mighty_run::manager::RunBinding;
    use mighty_run::service::{RunService, RunServiceOptions};

    common::korean();
    for allow in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let workspace =
            Workspace { id: Some("workspace".into()), path: Some(dir.path().to_string_lossy().into_owned()), ..Default::default() };
        let mut start = request(None);
        start.input = "Summarize".into();
        start.computer_use_guidance = true;
        let pane = RunSession {
            id: Some(start.session_id.clone()),
            workspace_id: workspace.id.clone(),
            provider: Some("codex".into()),
            settings: start.settings.clone(),
            ..Default::default()
        };
        let mut snapshot =
            AppSnapshot { workspaces: Some(vec![workspace.clone()]), sessions: Some(vec![Arc::new(pane)]), ..Default::default() };
        mighty_core::normalize::name_bots(&mut snapshot, |_| "ko");
        let pane = snapshot.session("codex-pane").unwrap().clone();
        assert!(pane.bot.is_some());
        let target = ComputerTarget::KakaoTalk("Sample room".into());
        start.local_computer_actions = LocalChat::capture(&pane, &workspace, Some(target.clone()));
        let options = RunServiceOptions {
            plugin_directory: common::plugin(dir.path()),
            permission_card: true,
            binding: Some(Arc::new(|_, _| {
                Some(RunBinding {
                    environment: Default::default(),
                    agent_io_socket: None,
                    arguments: vec!["--test-binding".to_string()],
                    redact: Arc::new(str::to_owned),
                    ended: None,
                    kept: Some(json!({"test":true})),
                })
            })),
            remote: None,
            configure: None,
            admitting: None,
            delegation: None,
        };
        let (service, _events) = RunService::new(snapshot, common::fake_catalog(&["--codex-approval-fixture", "--computer-card"]), options);
        let current = || service.manager().computer_turn("codex-pane", "workspace", "codex");
        assert!(current().is_none());
        for invalid in [
            StartRunRequest { unattended: true, ..start.clone() },
            StartRunRequest { resume_id: Some("not-the-same-thread".into()), ..start.clone() },
            StartRunRequest { handoff_prefix: Some("other".into()), ..start.clone() },
        ] {
            assert!(service.start_reached(invalid).await.is_err());
        }
        assert!(service.start_reached(start).await.unwrap().is_some());
        common::until(
            || !service.pending_permissions("codex-pane").is_empty() || !service.is_session_running("codex-pane"),
            10_000,
            "a computer tool card",
        )
        .await;
        let card = service
            .pending_permissions("codex-pane")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("expected an explicit card, got {:?}", service.snapshot().session("codex-pane").unwrap().logs()));
        assert!(service.has_active_run(), "a run waiting for an answer keeps the computer awake (MC-594)");
        let turn = current().unwrap();
        assert!(turn.live() && turn.same_chat(&pane, &workspace) && turn.permits(&target));
        assert!(service.manager().computer_turn("codex-pane", "other", "codex").is_none());
        assert!(service.manager().computer_turn("codex-pane", "workspace", "claude").is_none());
        let mut changed = (*pane).clone();
        changed.settings.as_mut().unwrap().permission_mode = "fullAccess".into();
        assert!(!turn.same_chat(&changed, &workspace));
        changed = (*pane).clone();
        changed.bot.as_mut().unwrap().handle = "other".into();
        assert!(!turn.same_chat(&changed, &workspace));
        assert!(!turn.permits(&ComputerTarget::KakaoTalk("a different room".into())));
        let snapshot = service.snapshot();
        let history = snapshot
            .session("codex-pane")
            .unwrap()
            .logs()
            .iter()
            .find_map(|l| l.text.as_deref().filter(|s| s.contains("Summarize")))
            .unwrap();
        assert!(history.contains("Sample room") && !history.contains("chat_read") && !history.contains("mighty_computer"));
        assert!(!dir.path().join("computer-called").exists());
        service.respond_to_tool_permission("codex-pane", &card.id, allow).await.unwrap();
        common::until(|| !service.is_session_running("codex-pane"), 10_000, "fixture turn completes").await;
        assert_eq!(service.snapshot().session("codex-pane").unwrap().status(), "completed");
        assert!(!turn.live() && current().is_none());
        assert_eq!(dir.path().join("computer-called").exists(), allow);
        service.dispose().await;
    }
}

/// MC-528: Codex 0.180.0 sends `item/mcpToolCall/progress` with only the call's id: it becomes the `item.updated` of that call, for this
/// thread's and turn's running MCP calls only, and an app that takes the run up still knows them.
#[test]
fn mcp_progress_is_tied_to_its_running_call() {
    let f = Fixture::new(None);
    f.ready();
    let updates = |f: &Fixture| -> Vec<Value> {
        let events = f.lists.lock().unwrap().events.clone();
        events.iter().map(|e| common::json(e)).filter(|e| e["type"] == "item.updated").collect()
    };
    let progress = |f: &Fixture, thread: &str, turn: &str, item: &str, message: Value| {
        f.notice("item/mcpToolCall/progress", json!({"threadId": thread, "turnId": turn, "itemId": item, "message": message}));
    };
    let item = |id: &str, status: &str| json!({"id": id, "type": "mcpToolCall", "server": "build", "tool": "run", "arguments": {"query": "all"}, "status": status});
    progress(&f, "thread-1", "turn-1", "call-1", json!("too early"));
    f.notice("item/started", json!({"threadId": "thread-1", "turnId": "turn-1", "item": item("call-1", "inProgress")}));
    f.notice("item/started", json!({"threadId": "thread-1", "turnId": "turn-1", "item": {"id": "cmd", "type": "commandExecution", "command": "ls", "status": "inProgress"}}));
    assert!(updates(&f).is_empty(), "a call without progress is shown as before");
    progress(&f, "other", "turn-1", "call-1", json!("another thread"));
    progress(&f, "thread-1", "other", "call-1", json!("another turn"));
    progress(&f, "thread-1", "turn-1", "unknown", json!("unknown call"));
    progress(&f, "thread-1", "turn-1", "cmd", json!("not an MCP call"));
    progress(&f, "thread-1", "turn-1", "call-1", json!("  "));
    progress(&f, "thread-1", "turn-1", "call-1", json!(5));
    assert!(updates(&f).is_empty());
    progress(&f, "thread-1", "turn-1", "call-1", json!("Working"));
    let shown = updates(&f);
    assert_eq!(shown.len(), 1);
    let call = &shown[0]["item"];
    assert_eq!(
        (&call["id"], &call["type"], &call["server"], &call["progress"]),
        (&json!("call-1"), &json!("mcp_tool_call"), &json!("build"), &json!("Working"))
    );

    let later = Fixture::new(None);
    later.channel.restore(&f.channel.kept(65_536));
    progress(&later, "thread-1", "turn-1", "call-1", json!("Still working"));
    assert_eq!(updates(&later).last().unwrap()["item"]["progress"], "Still working");

    f.notice("item/completed", json!({"threadId": "thread-1", "turnId": "turn-1", "item": item("call-1", "completed")}));
    progress(&f, "thread-1", "turn-1", "call-1", json!("late"));
    assert_eq!(updates(&f).len(), 1, "a finished call takes no more progress");
}

/// MC-528: a turn that ends with a question keeps the run open: the call it left without an end is said again without its progress.
#[test]
fn a_turn_left_waiting_on_an_answer_ends_the_progress_of_its_calls() {
    let f = Fixture::new(None);
    f.ready();
    let own = |mut value: Value| {
        value["threadId"] = json!("thread-1");
        value["turnId"] = json!("turn-1");
        value
    };
    f.notice(
        "item/started",
        own(json!({"item": {"id": "call-1", "type": "mcpToolCall", "server": "s", "tool": "t", "arguments": {}, "status": "inProgress"}})),
    );
    f.notice("item/mcpToolCall/progress", own(json!({"itemId": "call-1", "message": "Working"})));
    f.notice("item/completed", own(json!({"item": {"type": "agentMessage", "id": "a1", "text": "", "questions": [{"title": "Continue?", "options": ["Yes", "No"]}]}})));
    f.notice("turn/completed", json!({"threadId": "thread-1", "turn": {"id": "turn-1", "status": "completed"}}));
    assert!(!f.channel.turn_completed());
    let last = common::json(f.lists.lock().unwrap().events.last().unwrap());
    assert_eq!(last["item"]["id"], "call-1");
    assert!(last["item"].get("progress").is_none());
}
