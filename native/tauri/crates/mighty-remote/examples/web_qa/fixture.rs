//! What a simulated computer has, set by `fixture {…}` from web/qa/browser-cases.mjs, and what the browser asked of it. The computer
//! acts as the app does where the page shows the result: a request is answered or queued, a paused loop is paused.
use crate::support::desk::{Calls, Desk, World};
use mighty_composer::pending::SubmitReceipt;
use mighty_core::{
    json::Wire,
    model::{LogEntry, RunSession, Workspace},
    permission::ToolPermissionRequest,
};
use mighty_remote::{
    phone::desk::{
        ActionAnswer, MobileBotRequest, MobileDesktopAction, MobileError, MobileLoopRequest, MobilePaneExtras, MobileQueuedItem,
    },
    web::{Access, Scope},
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

#[derive(Default)]
pub struct Fixture {
    queued: Arc<Mutex<HashMap<String, Vec<String>>>>,
    settings: Arc<Mutex<HashMap<String, Value>>>,
}

fn strings(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

fn permission(value: &Value) -> ToolPermissionRequest {
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let input = value["input"].to_string();
    let mut request = ToolPermissionRequest::new(&text("id"), &text("pane"), &text("id"), &text("tool"), &input, &text("summary"));
    request.can_answer_questions = request.tool_name == "AskUserQuestion";
    request.can_answer_plan = request.tool_name == "ExitPlanMode";
    request.can_allow = !request.can_answer_questions && value["appOnly"] != true;
    request
}

fn change(desk: &Desk, id: &str, change: impl FnOnce(&mut RunSession)) {
    desk.update(|snapshot| {
        if let Some(pane) = snapshot.sessions_mut().iter_mut().find(|pane| pane.id() == id) {
            change(Arc::make_mut(pane));
        }
    });
}

impl Fixture {
    /// Everything named in `data` replaces what the computer had; the rest stays. Returns, and forgets, what the browser asked.
    pub fn apply(&self, world: &World, access: &Access, data: &Value) -> Value {
        let desk = &world.desk;
        if !data["workspaces"].is_null() {
            let folder = world.folder().to_string_lossy().into_owned();
            let rows: Vec<Workspace> = data["workspaces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| Workspace {
                    id: w["id"].as_str().map(str::to_owned),
                    name: w["name"].as_str().map(str::to_owned),
                    path: Some(folder.clone()),
                    ..Workspace::default()
                })
                .collect();
            desk.update(|snapshot| snapshot.workspaces = Some(rows));
        }
        if let Some(sessions) = data["sessions"].as_array() {
            desk.set_sessions(sessions.iter().map(|pane| RunSession::read(pane).unwrap()).collect());
        }
        for (field, kept) in [("queued", None), ("settings", Some(&self.settings))] {
            if let Some(rows) = data[field].as_object() {
                match kept {
                    Some(kept) => *kept.lock().unwrap() = rows.clone().into_iter().collect(),
                    None => *self.queued.lock().unwrap() = rows.iter().map(|(id, texts)| (id.clone(), strings(texts))).collect(),
                }
            }
        }
        let seen = {
            let mut calls = desk.calls();
            self.answer(&mut calls, Arc::downgrade(desk));
            if !data["running"].is_null() {
                calls.running = strings(&data["running"]).into_iter().collect();
            }
            if let Some(rows) = data["permissions"].as_array() {
                calls.permissions = rows.iter().map(permission).collect();
            }
            for (field, list) in [("capabilities", 0), ("agents", 1), ("changes", 2)] {
                if !data[field].is_null() {
                    let rows = strings(&data[field]);
                    match list {
                        0 => calls.extra_capabilities = rows,
                        1 => calls.agents = rows,
                        _ => calls.web_changes = rows,
                    }
                }
            }
            if let Some(on) = data["flow"].as_bool() {
                calls.web_flow = on;
            }
            for (field, kept) in [("bots", 0), ("loops", 1), ("rounds", 2)] {
                if let Some(value) = data.get(field) {
                    let value = Some(value.clone()).filter(|value| !value.is_null());
                    match kept {
                        0 => calls.web_bots = value,
                        1 => calls.loops = value,
                        _ => calls.rounds = value,
                    }
                }
            }
            let actions: Vec<_> = std::mem::take(&mut calls.actions).into_iter().map(|a| json!([a.action, a.session_id, a.body])).collect();
            let answered: Vec<_> =
                std::mem::take(&mut calls.answered).into_iter().map(|(pane, id, what)| json!([pane, id, what])).collect();
            let answers = std::mem::take(&mut calls.answers);
            let bots: Vec<_> = std::mem::take(&mut calls.web_bot_requests).into_iter().map(|r| json!([r.route, r.body])).collect();
            let loops: Vec<_> = std::mem::take(&mut calls.loop_requests).into_iter().map(|r| json!([r.verb, r.id, r.body])).collect();
            json!({"actions":actions, "answered":answered, "answers":answers, "bots":bots, "loops":loops})
        };
        if !data["scope"].is_null() {
            let scope: Scope = serde_json::from_value(data["scope"].clone()).unwrap();
            for browser in access.browsers() {
                access.set_scope(Some(&browser.id), scope.clone()).unwrap();
            }
            access.set_scope(None, scope).unwrap();
        }
        // The app tells its router of every change; here the state's own hook does.
        desk.update(|_| {});
        seen
    }

    fn answer(&self, calls: &mut Calls, desk: Weak<Desk>) {
        let (queued, settings) = (self.queued.clone(), self.settings.clone());
        calls.extras = Some(Arc::new(move |pane| MobilePaneExtras {
            queued: queued
                .lock()
                .unwrap()
                .get(pane.id())
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(n, text)| MobileQueuedItem { id: format!("q{n}"), text: text.clone(), ..Default::default() })
                .collect(),
            settings: settings.lock().unwrap().get(pane.id()).cloned(),
            ..Default::default()
        }));
        let queued = self.queued.clone();
        calls.queue_count = Some(Arc::new(move |id| queued.lock().unwrap().get(id).map_or(0, |rows| rows.len() as i32)));
        let (queued, settings, of) = (self.queued.clone(), self.settings.clone(), desk.clone());
        calls.action = Some(Arc::new(move |request| act(&of.upgrade().unwrap(), &queued, &settings, request)));
        let of = desk.clone();
        calls.web_bot_answer = Some(Arc::new(move |request| Ok(bot(&of.upgrade().unwrap(), request))));
        calls.loop_answer = Some(Arc::new(move |request| control(&desk.upgrade().unwrap(), request)));
    }
}

fn act(
    desk: &Desk,
    queued: &Mutex<HashMap<String, Vec<String>>>,
    settings: &Mutex<HashMap<String, Value>>,
    request: &MobileDesktopAction,
) -> Result<ActionAnswer, MobileError> {
    let id = &request.session_id;
    let running = desk.calls().running.contains(id);
    Ok(match request.action.as_str() {
        "web-submit" => {
            let text = request.body["text"].as_str().unwrap().to_owned();
            if running {
                queued.lock().unwrap().entry(id.clone()).or_default().push(text);
                return Ok(ActionAnswer::Receipt(SubmitReceipt::with_ids("queued", None, None)));
            }
            change(desk, id, |pane| {
                let logs = pane.logs.get_or_insert_default();
                for (kind, text) in [("user", text.clone()), ("assistant", format!("Done: {text}"))] {
                    logs.push(LogEntry::new(format!("{kind}-{}", logs.len()), kind, text, mighty_core::time::now_o(), None));
                }
                pane.status = Some("completed".into());
            });
            ActionAnswer::Receipt(SubmitReceipt::with_ids("started", Some("entry"), Some("run")))
        }
        "stop" => {
            desk.calls().running.remove(id);
            change(desk, id, |pane| pane.status = Some("stopped".into()));
            ActionAnswer::Value(json!(running))
        }
        "settings" => {
            if let Some(kept) = settings.lock().unwrap().get_mut(id) {
                for key in ["model", "permissionMode"] {
                    if let Some(value) = request.body.get(key) {
                        kept[key] = value.clone();
                    }
                }
            }
            change(desk, id, |pane| {
                if let Some(model) = request.body["model"].as_str() {
                    pane.model = Some(model.into());
                }
                if let Some(mode) = request.body["permissionMode"].as_str() {
                    pane.settings.get_or_insert_default().permission_mode = mode.into();
                }
            });
            ActionAnswer::Value(Value::Null)
        }
        "web-create" => {
            let pane = json!({"id":"made", "workspaceId":id, "title":"New window", "provider":request.body["provider"]});
            let pane = Arc::new(RunSession::read(&pane).unwrap());
            desk.update(|snapshot| snapshot.sessions_mut().push(pane));
            ActionAnswer::Value(json!("made"))
        }
        other => panic!("A browser cannot ask for {other}"),
    })
}

/// The rows of a list whose `key` is `value`, changed in place.
fn row(list: &mut Value, key: &str, value: &str, change: impl FnOnce(&mut Map<String, Value>)) {
    if let Some(row) = list.as_array_mut().into_iter().flatten().find(|row| row[key] == value) {
        change(row.as_object_mut().unwrap());
    }
}

fn bot(desk: &Desk, request: &MobileBotRequest) -> Value {
    let mut calls = desk.calls();
    let data = calls.web_bots.as_mut().unwrap();
    let (name, verb) = (request.route[1].as_str(), request.route[2].as_str());
    match verb {
        "sleep" | "wake" => row(&mut data["bots"], "handle", name, |bot| {
            bot.insert("asleep".into(), json!(verb == "sleep"));
            bot.insert("state".into(), json!(if verb == "sleep" { "asleep" } else { "idle" }));
        }),
        "enable" | "disable" => row(&mut data["bots"], "handle", name, |bot| {
            row(&mut bot["schedules"], "key", request.body["job"].as_str().unwrap(), |job| {
                job.insert("enabled".into(), json!(verb == "enable"));
            });
        }),
        "approve" | "skip" => data["approvals"].as_array_mut().unwrap().retain(|item| item["id"] != name),
        _ => {}
    }
    json!({"ok":true})
}

fn control(desk: &Desk, request: &MobileLoopRequest) -> Result<Value, MobileError> {
    let mut calls = desk.calls();
    let list = &mut calls.loops.as_mut().unwrap()["loops"];
    let body = &request.body;
    match request.verb.as_str() {
        "draft" => {
            return Ok(json!({
                "id":"draft", "workspaceId":body["workspaceId"], "goal":body["goal"],
                "limits":{"maxIterations":10, "maxMinutes":360, "maxCostUsd":5},
                "usedPoints":[{"id":"point", "text":"When a test fails twice: read its log first"}],
                "criteria":[
                    {"id":"tests", "text":"The tests pass", "level":"L2", "status":"pending", "check":{"command":"secret command"}},
                    {"id":"types", "text":"The types check", "level":"L1", "status":"pending"}
                ]
            }));
        }
        "start" => {
            list.as_array_mut().unwrap().push(json!({
                "id":"started", "workspaceId":body["workspaceId"], "paneId":"one", "title":body["goal"], "goal":body["goal"],
                "criteria":body["criteria"], "limits":body["limits"], "state":"running", "phase":"work", "iterations":[], "costUsd":0
            }));
            return Ok(list.as_array().unwrap().last().unwrap().clone());
        }
        _ => {}
    }
    let mut changed = Value::Null;
    row(list, "id", &request.id, |item| {
        match request.verb.as_str() {
            "note" => {
                item.insert(
                    "agentNotes".into(),
                    json!([{"id":"note", "from":"web", "text":body["text"], "at":mighty_core::time::now_o()}]),
                );
            }
            "point" => {
                let point = item["nextLoopPoint"].as_object_mut().unwrap();
                let save = body["save"] == true;
                point.insert("state".into(), json!(if save { "saved" } else { "dropped" }));
                for key in ["situation", "action"].into_iter().filter(|_| save) {
                    point.insert(key.into(), body[key].clone());
                }
            }
            verb => {
                let state = match verb {
                    "pause" => "paused",
                    "resume" => "running",
                    _ => "stopped",
                };
                item.insert("state".into(), json!(state));
                item.insert(
                    if verb == "stop" { "stopReason" } else { "pauseReason" }.into(),
                    if verb == "resume" { Value::Null } else { json!("person") },
                );
            }
        }
        changed = Value::Object(item.clone());
    });
    Ok(changed)
}
