//! MC-158: the m1 router's loop routes (`/m1/loops`, `/m1/loops/{id}/rounds`, `/m1/loops/{id}/{verb}`, `/m1/state`'s `loopsRevision`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use mighty_core::app_update_view;
use mighty_core::model::{AppSnapshot, MobileRemoteSettings, PlanRecord, RunSession, Workspace};
use mighty_core::permission::ToolPermissionRequest;
use mighty_core::shell::DelegationChildRow;
use mighty_delegation::delivery::DelegationDeliveryItem;
use mighty_files::changes::ChangeSet;
use mighty_platform::BoxFuture;
use mighty_remote::phone::desk::{
    ActionAnswer, MobileDesktopAction, MobileError, MobileImageResult, MobileLoopRequest, MobilePaneDigest, MobilePaneExtras, PhoneDesk,
};
use mighty_remote::phone::router::{Router, RouterOptions};
use mighty_remote::relay::connection::MobileDevice;
use mighty_run::antigravity::permissions::PermissionRequest;
use mighty_run::model::ModelCatalog;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_workmap::WorkMapModel;
use mighty_workmap::service::WorkMapStart;
use serde_json::{Value, json};

#[derive(Default)]
struct LoopDeskState {
    snapshot: AppSnapshot,
    shared: Vec<String>,
    loops: Option<Value>,
    loops_digest: Option<String>,
    rounds: Option<Result<Value, MobileError>>,
    requests: Vec<MobileLoopRequest>,
    rounds_asked: Vec<(String, Option<Vec<String>>)>,
    loops_asked: Vec<Option<Vec<String>>>,
}

struct LoopDesk {
    state: Mutex<LoopDeskState>,
}

impl LoopDesk {
    fn new() -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(LoopDeskState::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LoopDeskState> {
        self.state.lock().unwrap()
    }
}

impl PhoneDesk for LoopDesk {
    fn snapshot(&self) -> AppSnapshot {
        self.lock().snapshot.clone()
    }
    fn host_id(&self) -> String {
        "host-1".into()
    }
    fn host_name(&self) -> String {
        "Desk".into()
    }
    fn app_version(&self) -> String {
        "0.7.0".into()
    }
    fn shared_workspace_ids(&self) -> Vec<String> {
        self.lock().shared.clone()
    }
    fn is_remote_session(&self, _: &str) -> bool {
        false
    }
    fn is_session_running(&self, _: &str) -> bool {
        false
    }
    fn pending_permissions(&self, _: &str) -> Vec<ToolPermissionRequest> {
        vec![]
    }
    fn held_items(&self, _: &str) -> Vec<DelegationDeliveryItem> {
        vec![]
    }
    fn child_rows(&self) -> Vec<DelegationChildRow> {
        vec![]
    }
    fn antigravity_card(&self, _: &str) -> Option<PermissionRequest> {
        None
    }
    fn pending_antigravity_card(&self, _: &str, _: &str, _: &str) -> Option<PermissionRequest> {
        None
    }
    fn respond_to_tool_permission(&self, _: &str, _: &str, _: bool) -> BoxFuture<'_, Result<(), MobileError>> {
        Box::pin(async { Ok(()) })
    }
    fn answer_questionnaire(&self, _: &str, _: &str, _: IndexMap<String, UserQuestionAnswer>) -> BoxFuture<'_, Result<(), MobileError>> {
        Box::pin(async { Ok(()) })
    }
    fn answer_plan(&self, _: &str, _: &str, _: PlanDecision) -> BoxFuture<'_, Result<Option<PlanRecord>, MobileError>> {
        Box::pin(async { Ok(None) })
    }
    fn run_folder(&self, _: &str) -> Option<String> {
        None
    }
    fn originals_run(&self, _: &str, _: Option<&str>) -> Option<String> {
        None
    }
    fn file_changes(
        &self,
        _: String,
        _: String,
        _: Option<String>,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Option<ChangeSet>, MobileError>> {
        Box::pin(async { Ok(None) })
    }
    fn image_preview(&self, _: String, _: Vec<u8>) -> BoxFuture<'_, MobileImageResult> {
        Box::pin(async { MobileImageResult { image: None, reason: None } })
    }
    fn action(&self, _: MobileDesktopAction) -> BoxFuture<'_, Result<ActionAnswer, MobileError>> {
        Box::pin(async { Ok(ActionAnswer::Value(Value::Null)) })
    }
    fn extras(&self, _: &RunSession) -> MobilePaneExtras {
        MobilePaneExtras::default()
    }
    fn role_extras(&self, _: &RunSession) -> Option<MobilePaneExtras> {
        None
    }
    fn digest(&self, _: &RunSession) -> Option<MobilePaneDigest> {
        None
    }
    fn active_style(&self, _: &RunSession) -> Option<String> {
        None
    }
    fn app_update_read(&self) -> Option<Option<app_update_view::State>> {
        None
    }
    fn app_update_act(&self, _: bool) -> BoxFuture<'_, Result<(), MobileError>> {
        Box::pin(async { Ok(()) })
    }
    fn queue_count(&self, _: &str) -> Option<i32> {
        Some(0)
    }
    fn catalog(&self, _: &RunSession) -> Option<ModelCatalog> {
        None
    }
    fn work_map_read(&self, _: &Workspace) -> Option<BoxFuture<'_, Result<WorkMapModel, MobileError>>> {
        None
    }
    fn work_map_summarize(&self, _: &Workspace, _: &str) -> Option<BoxFuture<'_, Result<WorkMapStart, MobileError>>> {
        None
    }
    fn direct_endpoints(&self) -> Vec<String> {
        vec![]
    }
    fn extra_capabilities(&self) -> Vec<String> {
        vec!["loops".into()]
    }

    fn loops(&self, allowed: Option<&[String]>) -> Option<Value> {
        let mut s = self.lock();
        s.loops_asked.push(allowed.map(<[String]>::to_vec));
        s.loops.clone()
    }
    fn loops_digest(&self, _: Option<&[String]>) -> Option<String> {
        self.lock().loops_digest.clone()
    }
    fn loop_rounds(&self, id: &str, allowed: Option<&[String]>) -> Option<Result<Value, MobileError>> {
        let mut s = self.lock();
        s.rounds_asked.push((id.to_string(), allowed.map(<[String]>::to_vec)));
        s.rounds.clone()
    }
    fn loop_action(&self, request: MobileLoopRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        let has_loops = {
            let mut s = self.lock();
            if s.loops.is_some() {
                s.requests.push(request.clone());
                true
            } else {
                false
            }
        };
        Box::pin(async move {
            if !has_loops {
                return Err(MobileError::request(404, "Mobile route not found.", None));
            }
            Ok(json!({ "id": request.id, "state": "paused", "verb": request.verb }))
        })
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mighty-remote-{name}-{}-{}", std::process::id(), uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn route(router: &Router, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let device = MobileDevice { client_id: "phone-1".into(), name: "Phone".into(), direct: false, desktop: false };
    let raw = body.map(|v| serde_json::value::RawValue::from_string(v.to_string()).unwrap());
    let reply = router.route(device, method.into(), path.into(), raw).await;
    let json: Value = serde_json::from_str(&reply.body).unwrap();
    (reply.status, json)
}

#[tokio::test]
async fn mc158_the_loop_routes_follow_the_desk() {
    let temp = TempDir::new("mobile-loops");
    let desk = LoopDesk::new();
    let router = Router::new(desk.clone(), RouterOptions::new(temp.0.join("uploads"), "darwin"));

    // Desk without loops: routes are 404 and `/m1/state` carries no `loopsRevision`.
    assert_eq!(route(&router, "GET", "/m1/loops", None).await.0, 404);
    assert_eq!(route(&router, "GET", "/m1/loops/l1/rounds", None).await.0, 404);
    assert_eq!(route(&router, "POST", "/m1/loops/l1/pause", None).await.0, 404);
    let (_, state) = route(&router, "GET", "/m1/state", None).await;
    assert!(state.get("loopsRevision").is_none(), "no loopsRevision without loops: {state}");

    // Desk with loops: list, rounds, actions, and state `loopsRevision`.
    {
        let mut s = desk.lock();
        s.loops = Some(json!({ "enabled": true, "loops": [{ "id": "l1", "title": "Fix bug", "state": "running" }] }));
        s.loops_digest = Some("d1".into());
        s.rounds = Some(Ok(json!({ "rounds": { "r1": { "runId": "r1", "asked": "Fix it" } } })));
    }
    router.changed();
    let (status, list) = route(&router, "GET", "/m1/loops", None).await;
    assert!(status == 200 && list["protocol"] == 1 && list["enabled"] == true && list["loops"][0]["id"] == "l1", "{list}");
    assert_eq!(route(&router, "GET", "/m1/loops?since=1", None).await.0, 400, "list takes no query");

    let (_, state) = route(&router, "GET", "/m1/state", None).await;
    let first = state["loopsRevision"].as_i64().unwrap();
    let revision = state["revision"].as_i64().unwrap();
    desk.lock().loops_digest = Some("d2".into());
    router.changed();
    let (_, state) = route(&router, "GET", "/m1/state", None).await;
    assert_eq!(state["loopsRevision"].as_i64().unwrap(), first + 1, "moving digest increments loopsRevision");
    assert!(state["revision"].as_i64().unwrap() > revision, "moving digest wakes state long polls");

    let (status, rounds) = route(&router, "GET", "/m1/loops/l1/rounds", None).await;
    assert!(status == 200 && rounds["protocol"] == 1 && rounds["rounds"]["r1"]["asked"] == "Fix it", "{rounds}");
    assert_eq!(route(&router, "GET", "/m1/loops/l1/rounds?x=1", None).await.0, 400, "rounds takes no query");

    // Workspace scoping is forwarded on list, rounds, and actions.
    {
        let mut s = desk.lock();
        s.snapshot.mobile_remote = Some(MobileRemoteSettings { phone_shared_only: true, ..MobileRemoteSettings::default() });
        s.shared = vec!["ws-shared".into()];
    }
    let _ = route(&router, "GET", "/m1/loops", None).await;
    let _ = route(&router, "GET", "/m1/loops/loop%2D1/rounds", None).await;
    let (status, answer) = route(&router, "POST", "/m1/loops/loop%2D1/pause", None).await;
    assert!(status == 200 && answer["protocol"] == 1 && answer["id"] == "loop-1" && answer["verb"] == "pause", "{answer}");
    let _ = route(&router, "POST", "/m1/loops/l1/resume", Some(json!({}))).await;
    let _ = route(&router, "POST", "/m1/loops/l1/stop", None).await;

    // Bad methods, queries, or paths never reach the desk.
    assert_eq!(route(&router, "POST", "/m1/loops/l1/pause?x=1", None).await.0, 400);
    assert_eq!(route(&router, "POST", "/m1/loops/l1", None).await.0, 404);
    assert_eq!(route(&router, "GET", "/m1/loops/l1/pause", None).await.0, 404);
    assert_eq!(route(&router, "GET", "/m1/loops/l1", None).await.0, 404);

    let s = desk.lock();
    assert_eq!(s.loops_asked.last().unwrap(), &Some(vec!["ws-shared".to_string()]));
    assert_eq!(s.rounds_asked.last().unwrap(), &("loop-1".to_string(), Some(vec!["ws-shared".to_string()])));
    assert_eq!(s.requests.len(), 3);
    assert_eq!((s.requests[0].id.as_str(), s.requests[0].verb.as_str(), s.requests[0].device.as_str()), ("loop-1", "pause", "phone-1"));
    assert_eq!(s.requests[0].allowed, Some(vec!["ws-shared".to_string()]));
    assert_eq!(s.requests[1].verb, "resume");
    assert_eq!(s.requests[2].verb, "stop");
}
