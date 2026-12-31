//! MC-499: the rows of docs/web-client.md's m1 table that had no check of their own.
mod support;
use mighty_core::graph::MightyGraphRun;
use mighty_core::model::LogEntry;
use mighty_core::permission::ToolPermissionRequest;
use mighty_remote::{
    phone::{desk::MobileError, router::WebRouter},
    relay::connection::MobileReply,
    web::{Access, Admission, Approve, Credentials, Lease, Scope},
};
use serde_json::{Value, json};
use std::sync::Arc;
use support::desk::{World, pane};
use uuid::Uuid;

fn data(reply: &MobileReply) -> Value {
    serde_json::from_str(&reply.body).unwrap()
}

fn full() -> Scope {
    Scope { execute: true, respond: true, workspaces: vec!["w".into()], ..Scope::read_only() }
}

struct Subject {
    world: World,
    router: WebRouter,
    store: Arc<Access>,
    lease: Lease,
}

impl Subject {
    async fn new(scope: Scope) -> Self {
        let world = World::new("web-contract");
        world.desk.set_sessions(vec![pane("pane", "w")]);
        let router = WebRouter::new(&world.router, scope.clone());
        let store = Arc::new(Access::open(world.temp.path().join("web.json"), "server").unwrap());
        store.set_enabled(true).unwrap();
        store.set_scope(None, scope).unwrap();
        let code = store.issue().unwrap();
        let Admission::Pending(request) = store.admit(Credentials::Pair { code: code.to_string(), name: "tab".into() }).unwrap() else {
            panic!()
        };
        let approve: Approve = Arc::new(|_| Box::pin(async { true }));
        let lease = store.approve(request, &approve).await.unwrap().0;
        Self { world, router, store, lease }
    }
    async fn get(&self, path: &str) -> MobileReply {
        self.store.request(&self.lease, &self.router, "GET", path, None).await
    }
    async fn post(&self, path: &str, input: Value, bot: Option<Value>) -> MobileReply {
        let mut body = json!({"actionId":Uuid::new_v4().to_string(),"input":input});
        if let Some(bot) = bot {
            body["bot"] = bot;
        }
        self.store.request(&self.lease, &self.router, "POST", path, Some(body)).await
    }
}

fn bots(world: &World) {
    let mut calls = world.desk.calls();
    calls.extra_capabilities = vec!["bots".into()];
    calls.web_bots = Some(json!({
        "bots":[{"handle":"reviewer","id":"pane"}],
        "reports":[],
        "approvals":[{"id":"approval","paneId":"pane","handle":"reviewer"}]
    }));
}

#[tokio::test]
async fn bot_actions_name_the_pane_and_forward_the_schedule_key() {
    let desk = Subject::new(full()).await;
    bots(&desk.world);
    let list = desk.get("/m1/bots").await;
    assert_eq!(list.status, 200);
    assert_eq!(data(&list)["bots"][0]["handle"], "reviewer");
    let run = "/m1/bots/reviewer/run";
    // The browser's pane and the handle's pane must be the same bot.
    let other = desk.post(run, json!({"job":"Review"}), Some(json!({"paneId":"other","jobKey":"k"}))).await;
    assert_eq!(other.status, 409);
    assert_eq!(desk.post(run, json!({"job":"Review"}), None).await.status, 400);
    assert_eq!(desk.post(run, json!({"job":"Review"}), Some(json!({"paneId":"pane"}))).await.status, 400);
    assert_eq!(desk.post("/m1/bots/nobody/run", json!({"job":"Review"}), Some(json!({"paneId":"pane","jobKey":"k"}))).await.status, 404);
    assert!(desk.world.desk.calls().web_bot_requests.is_empty());
    // The app compares the key with the name; a changed schedule is its 409.
    desk.world.desk.calls().web_bot_answer =
        Some(Arc::new(|request| if request.body["jobKey"] == "k" { Ok(json!({"ok":true})) } else { Err(MobileError::Changed) }));
    let ok = desk.post(run, json!({"job":"Review"}), Some(json!({"paneId":"pane","jobKey":"k"}))).await;
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert_eq!(desk.post(run, json!({"job":"Review"}), Some(json!({"paneId":"pane","jobKey":"moved"}))).await.status, 409);
    let calls = desk.world.desk.calls();
    let sent = &calls.web_bot_requests[0];
    assert_eq!(sent.route, ["bots", "reviewer", "run"]);
    assert_eq!(sent.body["paneId"], "pane");
    assert_eq!(sent.body["jobKey"], "k");
    assert_eq!(sent.allowed.as_deref(), Some(&["w".to_string()][..]));
}

#[tokio::test]
async fn a_bot_approval_is_answered_once_and_needs_the_respond_grant() {
    let reader = Subject::new(Scope { respond: false, ..full() }).await;
    bots(&reader.world);
    assert_eq!(reader.post("/m1/bot-approvals/approval/approve", json!({}), Some(json!({"paneId":"pane"}))).await.status, 403);
    let desk = Subject::new(full()).await;
    bots(&desk.world);
    let approve = "/m1/bot-approvals/approval/approve";
    assert_eq!(desk.post("/m1/bot-approvals/gone/approve", json!({}), Some(json!({"paneId":"pane"}))).await.status, 404);
    assert_eq!(desk.post(approve, json!({}), Some(json!({"paneId":"other"}))).await.status, 409);
    assert_eq!(desk.post(approve, json!({}), Some(json!({"paneId":"pane"}))).await.status, 200);
    // Another tab, another action ID: the decision was already taken.
    assert_eq!(desk.post("/m1/bot-approvals/approval/skip", json!({}), Some(json!({"paneId":"pane"}))).await.status, 409);
    assert_eq!(desk.world.desk.calls().web_bot_requests.len(), 1);
}

#[tokio::test]
async fn a_run_report_is_read_only_from_a_shared_pane() {
    let desk = Subject::new(Scope::read_only()).await;
    let mut shared = pane("pane", "w");
    shared.graph_runs = Some(vec![MightyGraphRun {
        id: Some("run1".into()),
        input: Some("check the build".into()),
        status: Some("completed".into()),
        final_output: Some("all green".into()),
        agents: Some(vec![]),
        root_entries: Some(vec![]),
        result_entries: Some(vec![]),
        ..Default::default()
    }]);
    desk.world.desk.set_sessions(vec![shared]);
    let reader = WebRouter::new(&desk.world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let get = |path: &'static str| reader.request("browser", "GET", path, Default::default());
    let found = get("/m1/sessions/pane/runs/run1").await;
    assert_eq!(found.status, 200);
    assert_eq!(
        data(&found),
        json!({"protocol":1,"id":"run1","sessionId":"pane","status":"completed","input":"check the build","result":"all green"})
    );
    assert_eq!(get("/m1/sessions/pane/runs/none").await.status, 404);
    let hidden = WebRouter::new(&desk.world.router, Scope::read_only());
    assert_eq!(hidden.request("browser", "GET", "/m1/sessions/pane/runs/run1", Default::default()).await.status, 404);
}

fn loops(world: &World, state: &str) {
    let mut calls = world.desk.calls();
    calls.extra_capabilities = vec!["loops".into(), "loopControl".into()];
    calls.agents = vec!["claude".into()];
    calls.loops = Some(json!({"enabled":true,"loops":[
        {"id":"l1","workspaceId":"w","paneId":"pane","state":state,"goal":"fix","computer":null,
         "criteria":[{"id":"c1","text":"tests","check":{"kind":"command","command":"npm test"}}],"secret":"x"},
        {"id":"l2","workspaceId":"other","paneId":"elsewhere","state":"running"}
    ]}));
    calls.loop_answer = Some(Arc::new(|request| match request.verb.as_str() {
        "draft" => Ok(json!({"id":"draft1","workspaceId":"w","goal":"fix the title",
            "criteria":[{"id":"c1","text":"tests","check":{"kind":"command","command":"npm test"}}],
            "limits":{"maxIterations":5,"maxMinutes":60,"maxCostUsd":1.0}})),
        "note" => Err(MobileError::request(429, "Too many notes.", None)),
        _ => Ok(json!({"id":"l1","state":"paused"})),
    }));
}

#[tokio::test]
async fn loops_list_only_shared_rows_and_start_only_from_this_connections_draft() {
    let desk = Subject::new(full()).await;
    loops(&desk.world, "running");
    let list = data(&desk.get("/m1/loops").await);
    assert_eq!(list["loops"].as_array().unwrap().len(), 1);
    assert_eq!(list["loops"][0]["id"], "l1");
    assert!(!list.to_string().contains("npm test") && !list.to_string().contains("secret"));
    let start = json!({"workspaceId":"w","goal":"fix the title","draftId":"draft1","agent":"claude","criteria":["c1"],
        "limits":{"maxIterations":3,"maxMinutes":60,"maxCostUsd":1.0}});
    assert_eq!(desk.post("/m1/loops/start", start.clone(), None).await.status, 409);
    let draft = desk.post("/m1/loops/draft", json!({"workspaceId":"w","goal":"fix the title"}), None).await;
    assert_eq!(draft.status, 200, "{}", draft.body);
    assert!(!draft.body.contains("npm test"));
    let mut more = start.clone();
    more["limits"]["maxIterations"] = json!(6);
    assert_eq!(desk.post("/m1/loops/start", more, None).await.status, 400);
    // Another connection never holds this draft.
    let other = WebRouter::new(&desk.world.router, full());
    let body = json!({"actionId":Uuid::new_v4().to_string(),"input":start});
    assert_eq!(desk.store.request(&desk.lease, &other, "POST", "/m1/loops/start", Some(body)).await.status, 409);
    assert_eq!(desk.post("/m1/loops/start", start.clone(), None).await.status, 200);
    let started = desk.world.desk.calls().loop_requests.last().cloned().unwrap();
    assert_eq!(started.verb, "start");
    assert_eq!(started.body["criteria"][0]["check"]["command"], "npm test");
    assert!(!started.body.contains_key("draftId"));
    // Used once.
    assert_eq!(desk.post("/m1/loops/start", start, None).await.status, 409);
}

/// MC-578: the browser picks what happens after the criteria pass, and answers what a finished loop taught.
#[tokio::test]
async fn a_browser_picks_a_loops_improvement_and_answers_its_next_point() {
    let desk = Subject::new(full()).await;
    loops(&desk.world, "running");
    assert_eq!(desk.post("/m1/loops/draft", json!({"workspaceId":"w","goal":"fix the title"}), None).await.status, 200);
    let start = json!({"workspaceId":"w","goal":"fix the title","draftId":"draft1","agent":"claude","criteria":["c1"],
        "limits":{"maxIterations":3,"maxMinutes":60,"maxCostUsd":1.0},
        "improve":{"lenses":["ux","security"],"rounds":2},"judge":"auto","rubric":"easy to find","propose":"ask","usePoints":false});
    assert_eq!(desk.post("/m1/loops/start", start, None).await.status, 200);
    let started = desk.world.desk.calls().loop_requests.last().cloned().unwrap();
    assert_eq!(started.body["improve"], json!({"lenses":["ux","security"],"rounds":2}));
    assert_eq!((&started.body["judge"], &started.body["rubric"]), (&json!("auto"), &json!("easy to find")));
    assert_eq!((&started.body["propose"], &started.body["usePoints"]), (&json!("ask"), &json!(false)));

    let save = json!({"save":true,"situation":"when x","action":"do y"});
    assert_eq!(desk.post("/m1/loops/l1/point", save.clone(), None).await.status, 409, "it still runs");
    loops(&desk.world, "passed");
    assert_eq!(desk.post("/m1/loops/l1/point", json!({"save":false,"entryId":"e"}), None).await.status, 400);
    assert_eq!(desk.post("/m1/loops/l2/point", save.clone(), None).await.status, 404);
    assert_eq!(desk.post("/m1/loops/l1/point", save.clone(), None).await.status, 200);
    let answered = desk.world.desk.calls().loop_requests.last().cloned().unwrap();
    assert_eq!((answered.verb.as_str(), Value::Object(answered.body)), ("point", save));
}

#[tokio::test]
async fn a_loop_note_is_limited_and_an_ended_loop_takes_nothing() {
    let desk = Subject::new(full()).await;
    loops(&desk.world, "running");
    assert_eq!(desk.post("/m1/loops/l1/note", json!({"text":"look at the logs"}), None).await.status, 429);
    assert_eq!(desk.post("/m1/loops/l1/pause", json!({}), None).await.status, 200);
    assert_eq!(desk.post("/m1/loops/l2/pause", json!({}), None).await.status, 404);
    loops(&desk.world, "passed");
    for verb in ["note", "pause", "resume", "stop"] {
        let input = if verb == "note" { json!({"text":"more"}) } else { json!({}) };
        assert_eq!(desk.post(&format!("/m1/loops/l1/{verb}"), input, None).await.status, 409, "{verb}");
    }
    assert_eq!(desk.world.desk.calls().loop_requests.len(), 2);
}

#[tokio::test]
async fn answers_reach_only_a_pending_question() {
    let desk = Subject::new(full()).await;
    {
        let mut calls = desk.world.desk.calls();
        calls.running.insert("pane".into());
        let mut question = ToolPermissionRequest::new(
            "q",
            "pane",
            "t",
            "AskUserQuestion",
            r#"{"questions":[{"header":"target","question":"Which?","multiSelect":false,"options":[]}]}"#,
            "choose",
        );
        question.can_answer_questions = true;
        question.can_allow = false;
        calls.permissions = vec![question, ToolPermissionRequest::new("tool", "pane", "t", "Bash", "{}", "run")];
    }
    let answers = json!({"Which?":{"selectedOptions":["a"]}});
    let answer = |request: &str| json!({"requestId":request,"runId":"pane","answers":answers});
    assert_eq!(desk.post("/m1/sessions/pane/answers", answer("tool"), None).await.status, 409);
    assert_eq!(desk.post("/m1/sessions/pane/answers", answer("q"), None).await.status, 200);
    assert_eq!(desk.post("/m1/sessions/pane/answers", answer("q"), None).await.status, 409);
    let calls = desk.world.desk.calls();
    assert_eq!(calls.answered, [("pane".to_string(), "q".to_string(), "1 answers".to_string())]);
}

#[tokio::test]
async fn an_entries_page_holds_one_to_a_hundred_and_never_more_than_a_reply_can_carry() {
    let world = World::new("web-entries");
    let mut long = pane("pane", "w");
    long.logs = Some(
        (0..120).map(|n| LogEntry::new(format!("e{n}"), "assistant", "x".repeat(16 * 1024), mighty_core::time::now_o(), None)).collect(),
    );
    world.desk.set_sessions(vec![long]);
    let router = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let get = |path: String| {
        let router = router.clone();
        async move { router.request("browser", "GET", &path, Default::default()).await }
    };
    let page = get("/m1/sessions/pane/entries?limit=1".into()).await;
    assert_eq!(page.status, 200);
    assert_eq!(data(&page)["entries"].as_array().unwrap().len(), 1);
    assert_eq!(get("/m1/sessions/pane/entries?limit=10&before=e5".into()).await.status, 200);
    for limit in ["0", "101", "-1", "many"] {
        assert_eq!(get(format!("/m1/sessions/pane/entries?limit={limit}")).await.status, 400, "{limit}");
    }
    assert_eq!(get("/m1/sessions/pane/entries?limit=100".into()).await.status, 413);
    assert_eq!(get("/m1/sessions/pane/entries?cursor=1".into()).await.status, 400);
}
