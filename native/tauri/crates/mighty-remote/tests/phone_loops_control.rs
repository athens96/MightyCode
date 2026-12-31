//! Tests for the m1 router's loopControl routes (`POST /m1/loops/draft`, `POST /m1/loops/start`,
//! `POST /m1/loops/{id}/note`, `POST /m1/loops/{id}/forget`).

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
struct State {
    snapshot: AppSnapshot,
    shared: Vec<String>,
    requests: Vec<MobileLoopRequest>,
}

struct ControlDesk {
    state: Mutex<State>,
}

impl ControlDesk {
    fn new() -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State::default()) })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl PhoneDesk for ControlDesk {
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
        "0.7.1".into()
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
        vec!["loops".into(), "loopControl".into()]
    }
    fn loops(&self, _: Option<&[String]>) -> Option<Value> {
        Some(
            json!({ "enabled": true, "loops": [{ "id": "loop-1", "nextLoopPoint": { "state": "proposed" }, "usedPoints": [{ "id": "e" }] }] }),
        )
    }
    fn loops_digest(&self, _: Option<&[String]>) -> Option<String> {
        Some("d1".into())
    }
    fn loop_action(&self, request: MobileLoopRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        self.lock().requests.push(request.clone());
        Box::pin(async move { Ok(json!({ "id": request.id, "verb": request.verb, "body": request.body, "usedPoints": [] })) })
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
async fn loop_control_routes_forward_draft_start_note_and_forget_with_scope() {
    let temp = TempDir::new("mobile-loop-control");
    let desk = ControlDesk::new();
    {
        let mut s = desk.lock();
        s.snapshot.mobile_remote = Some(MobileRemoteSettings { phone_shared_only: true, ..MobileRemoteSettings::default() });
        s.shared = vec!["ws-1".into()];
    }
    let router = Router::new(desk.clone(), RouterOptions::new(temp.0.join("uploads"), "darwin"));

    let (status, draft) = route(&router, "POST", "/m1/loops/draft", Some(json!({ "workspaceId": "ws-1" }))).await;
    assert_eq!(status, 200);
    assert_eq!(draft["verb"], "draft");
    assert_eq!(draft["id"], "");

    let (status, start) = route(&router, "POST", "/m1/loops/start", Some(json!({ "workspaceId": "ws-1", "goal": "ship" }))).await;
    assert_eq!(status, 200);
    assert_eq!(start["verb"], "start");
    assert_eq!(start["id"], "");

    let (status, note) = route(&router, "POST", "/m1/loops/loop-1/note", Some(json!({ "text": "update" }))).await;
    assert_eq!(status, 200);
    assert_eq!(note["id"], "loop-1");
    assert_eq!(note["verb"], "note");

    let (status, forget) = route(&router, "POST", "/m1/loops/loop-1/forget", Some(json!({ "discard": true }))).await;
    assert_eq!(status, 200);
    assert_eq!(forget["id"], "loop-1");
    assert_eq!(forget["verb"], "forget");

    // Arbitrary 3-segment POST paths remain 404 and queries on draft/start remain 400.
    assert_eq!(route(&router, "POST", "/m1/loops/other", None).await.0, 404);
    assert_eq!(route(&router, "POST", "/m1/loops/draft?x=1", Some(json!({}))).await.0, 400);
    assert_eq!(route(&router, "GET", "/m1/loops/draft", None).await.0, 404);

    let reqs = &desk.lock().requests;
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].allowed, Some(vec!["ws-1".to_string()]));
    assert_eq!(reqs[2].body.get("text").and_then(Value::as_str), Some("update"));
    assert_eq!(reqs[3].body.get("discard").and_then(Value::as_bool), Some(true));
}

/// MC-526, MC-578: a phone reads and answers what a loop taught; a connected computer is told of none.
#[tokio::test]
async fn the_points_between_loops_go_to_phones_and_not_to_connected_computers() {
    let temp = TempDir::new("mobile-loop-points");
    let desk = ControlDesk::new();
    let router = Router::new(desk.clone(), RouterOptions::new(temp.0.join("uploads"), "darwin"));

    let (status, list) = route(&router, "GET", "/m1/loops", None).await;
    assert_eq!((status, list["loops"][0]["nextLoopPoint"]["state"].as_str()), (200, Some("proposed")));
    let (status, _) = route(&router, "POST", "/m1/loops/loop-1/point", Some(json!({ "save": false }))).await;
    assert_eq!((status, desk.lock().requests[0].verb.as_str()), (200, "point"));

    assert_eq!(router.mirror_loops(&["ws-1".into()]).unwrap()["loops"], json!([{ "id": "loop-1" }]));
    let answer = router.mirror_loop_action("remote-mirror", "loop-1", "pause", serde_json::Map::new(), vec!["ws-1".into()]).await.unwrap();
    assert!(answer.get("usedPoints").is_none() && answer["verb"] == "pause", "{answer}");
}
