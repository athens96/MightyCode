//! Browser requests go through a positive route list over a separate projection of the desk.
//! A browser cannot acquire a phone device or call a route added for the phone in future.
use std::collections::HashSet;

use super::*;
use crate::identity::hash;
use crate::web::{Intent, Scope, Target};

pub(super) mod flow;
mod loops;
pub(super) mod row;
pub(super) use loops::loop_list;

/// While the host signals nothing, a browser's state is still read this often: a bot, loop or approval can change without a run event.
const QUIET_PASS: Duration = Duration::from_secs(5);
/// MC-514: while the browser's tab is hidden (it says so in a `visibility` frame), its state is looked at only this often.
const HIDDEN_PASS: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Watch {
    seen: u64,
    at: Option<std::time::Instant>,
    hidden: bool,
    // The last look while hidden, or the last before the tab was hidden.
    looked: Option<std::time::Instant>,
}

#[derive(Clone)]
pub struct WebRouter {
    router: Router,
    // The host's own router, whose count of moves tells when a pass can find something.
    source: Arc<Inner>,
    scope: Scope,
    /// MC-523: the browser, as its requests are marked.
    from: RequestSource,
    draft: Arc<Mutex<Option<loops::Draft>>>,
    watch: Arc<Mutex<Watch>>,
}

fn denied() -> MobileError {
    request(403, "Not allowed from this browser.")
}

/// This subset of pending permissions is counted as computer-only in the inbox.
/// Plans and questions have their own response routes, independent of "allow once".
pub(super) fn computer_only(p: &ToolPermissionRequest) -> bool {
    !p.can_answer_plan && !p.can_answer_questions && !p.can_allow
}

fn parts(path: &str) -> Result<Vec<String>, MobileError> {
    let (base, query) = path.split_once('?').unwrap_or((path, ""));
    if !base.starts_with("/m1/") || path.contains(['#', '\\']) || path.chars().any(char::is_control) {
        return Err(not_found());
    }
    let parts: Vec<String> = base[1..].split('/').map(unescape).collect();
    if parts.iter().any(|s| {
        s.is_empty() || s.trim() != s || s == "." || s == ".." || s.contains(['/', '\\', '?', '#', '%']) || s.chars().any(char::is_control)
    }) {
        return Err(not_found());
    }
    let asked = match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["m1", "sessions", _, "entries"] => true,
        ["m1", "sessions", _, "mighty"] => flow_view(path).is_some(),
        _ => false,
    };
    if !query.is_empty() && !asked {
        return Err(MobileError::Invalid);
    }
    Ok(parts)
}

/// MC-538: the presentation a browser asks the flow for (`?view=timeline`); none is the pane's own.
fn flow_view(path: &str) -> Option<&'static str> {
    match path.split_once('?')?.1 {
        "view=timeline" => Some("timeline"),
        "view=diagram" => Some("diagram"),
        _ => None,
    }
}

fn check_fields(input: &Map<String, Value>, fields: &[&str]) -> Result<(), MobileError> {
    if input.keys().all(|key| fields.contains(&key.as_str())) { Ok(()) } else { Err(MobileError::Invalid) }
}

impl WebRouter {
    pub fn new(source: &Router, scope: Scope) -> Self {
        let inner = &source.inner;
        let options = RouterOptions::new(inner.options.uploads.clone(), inner.options.platform);
        Self {
            router: Router::build(inner.desk.clone(), options, Some(scope.clone())),
            source: inner.clone(),
            scope,
            from: RequestSourceKind::Web.into(),
            draft: Default::default(),
            watch: Default::default(),
        }
    }

    /// MC-523: with the allowed browser's name, which its requests keep.
    pub fn named(mut self, name: &str) -> Self {
        self.from = RequestSource::named(RequestSourceKind::Web, name);
        self
    }

    fn agents(&self) -> Vec<String> {
        let inner = &self.router.inner;
        inner.desk.web_agents().into_iter().filter(|agent| Scope::allows_agent(agent, inner.options.platform)).collect()
    }

    pub(crate) fn has_scope(&self, scope: &Scope) -> bool {
        self.scope == *scope
    }

    pub(crate) fn visible(&self, intent: &Intent) -> bool {
        if !self.scope.read || !(if intent.decision.is_some() { self.scope.respond } else { self.scope.execute }) {
            return false;
        }
        let desk = &self.router.inner.desk;
        let snapshot = desk.snapshot();
        match &intent.target {
            Target::Workspace(id) => snapshot.workspace(id).is_some_and(|w| self.scope.allows_workspace(w)),
            Target::Pane(id) => snapshot
                .session(id)
                .is_some_and(|p| self.scope.allows_pane(&snapshot, p, self.router.inner.options.platform) && !desk.is_remote_session(id)),
            Target::Loop(id) => loop_list(desk.as_ref(), &self.scope, &snapshot, self.router.inner.options.platform)
                .is_some_and(|data| data["loops"].as_array().is_some_and(|items| items.iter().any(|item| item["id"] == *id))),
        }
    }

    /// Resolve names and approval IDs to a scoped target before claiming an action.
    pub(crate) fn intent(&self, path: &str, input: &Map<String, Value>) -> Result<Intent, u16> {
        let route = parts(path).map_err(|_| 404u16)?;
        let route: Vec<_> = route.iter().map(String::as_str).collect();
        let desk = &self.router.inner.desk;
        let mut decision = None;
        let target = match route.as_slice() {
            ["m1", "workspaces", id, "sessions"] => Target::Workspace((*id).into()),
            ["m1", "sessions", id, "submit" | "stop"] => Target::Pane((*id).into()),
            // MC-506: only a browser the desktop let run work and change a pane's model and permission mode.
            ["m1", "sessions", id, "settings"] if self.scope.changes_settings() => Target::Pane((*id).into()),
            ["m1", "sessions", _, "settings"] => return Err(403),
            ["m1", "sessions", id, "permission" | "answers" | "plan"] => {
                let request = required(input, "requestId").map_err(|_| 400u16)?;
                let run = required(input, "runId").map_err(|_| 400u16)?;
                decision = Some(hash(&json!(["session", id, run, request]).to_string()));
                Target::Pane((*id).into())
            }
            ["m1", "loops", "draft" | "start"] => Target::Workspace(required(input, "workspaceId").map_err(|_| 400u16)?.into()),
            ["m1", "loops", id, "note" | "stop" | "pause" | "resume" | "proposal" | "point"] => Target::Loop((*id).into()),
            ["m1", "bots", _, "run" | "sleep" | "wake" | "enable" | "disable"] | ["m1", "bot-approvals", _, "approve" | "skip"] => {
                let data = desk.web_bots(&self.scope).ok_or(404u16)?;
                let pane = if route[1] == "bots" {
                    data["bots"].as_array().and_then(|items| items.iter().find(|b| b["handle"] == route[2])).and_then(|b| b["id"].as_str())
                } else {
                    decision = Some(hash(&json!(["bot", route[2]]).to_string()));
                    data["approvals"]
                        .as_array()
                        .and_then(|items| items.iter().find(|a| a["id"] == route[2]))
                        .and_then(|a| a["paneId"].as_str())
                };
                let pane = pane.ok_or(404u16)?;
                if Some(pane) != text(input, "paneId") {
                    return Err(409);
                }
                Target::Pane(pane.into())
            }
            _ => return Err(404),
        };
        let intent = Intent { target, decision };
        if !(if intent.decision.is_some() { self.scope.respond } else { self.scope.execute }) {
            return Err(403);
        }
        if !self.visible(&intent) {
            return Err(404);
        }
        Ok(intent)
    }

    /// The browser's tab was hidden or shown. Hidden, [`Self::observe`] looks at most every [`HIDDEN_PASS`]; shown, at once again.
    pub fn set_hidden(&self, hidden: bool) {
        self.watch.lock().unwrap_or_else(|p| p.into_inner()).hidden = hidden;
    }

    /// A scoped state revision, never another device's session id or revision. A full pass (every pane's summary, the bots and
    /// the loops) runs when the host's router saw something move, after this connection's own action, or every [`QUIET_PASS`];
    /// every time while the host's router sees only some workspaces. A hidden tab's connection looks only every [`HIDDEN_PASS`].
    pub fn observe(&self) -> Option<i64> {
        if !self.scope.read {
            return None;
        }
        {
            let mut watch = self.watch.lock().unwrap_or_else(|p| p.into_inner());
            if watch.hidden && watch.looked.is_some_and(|at| at.elapsed() < HIDDEN_PASS) {
                return None;
            }
            watch.looked = Some(std::time::Instant::now());
        }
        // The host's own pass is cheap unless its change hook marked something since the last one (its tick may have run it).
        let _ = self.source.observe();
        let epoch = self.source.moves.load(Ordering::SeqCst);
        // A host router that sees only the phone's shared workspaces misses a change in another one this browser may see.
        let partial = self.source.partial.load(Ordering::SeqCst);
        {
            let mut watch = self.watch.lock().unwrap_or_else(|p| p.into_inner());
            if partial || watch.seen != epoch || watch.at.is_none_or(|at| at.elapsed() >= QUIET_PASS) {
                watch.seen = epoch;
                watch.at = Some(std::time::Instant::now());
                self.router.changed();
            }
        }
        self.router.observe();
        self.router.take_notifications().into_iter().find(|(s, _)| s == "state").map(|(_, v)| v)
    }

    pub async fn request(&self, device: &str, method: &str, path: &str, input: Map<String, Value>) -> MobileReply {
        match self.dispatch(device, method, path, input).await {
            Ok(reply) => reply,
            Err(error) => error_reply(error),
        }
    }

    /// What a request another agent sent may be named by here (MC-523): the `@handle` or the title of a pane this browser sees.
    fn agent_names(&self, snapshot: &AppSnapshot) -> HashSet<String> {
        snapshot
            .sessions()
            .iter()
            .filter(|pane| self.scope.allows_pane(snapshot, pane, self.router.inner.options.platform))
            .flat_map(|pane| [pane.bot.as_ref().map(|bot| format!("@{}", bot.handle)), Some(pane.title().to_owned())])
            .flatten()
            .filter_map(|name| RequestSource::named(RequestSourceKind::Agent, &name).name)
            .collect()
    }

    async fn dispatch(&self, device: &str, method: &str, path: &str, mut input: Map<String, Value>) -> Routed {
        if !self.scope.read {
            return Err(denied());
        }
        let parts = parts(path)?;
        let route: Vec<&str> = parts.iter().map(String::as_str).collect();
        let inner = &self.router.inner;
        let desk = &inner.desk;
        let capabilities = desk.extra_capabilities();
        let has = |name: &str| capabilities.iter().any(|c| c == name);
        let snapshot = desk.snapshot();
        let session = |id: &str| {
            snapshot
                .session(id)
                .filter(|pane| self.scope.allows_pane(&snapshot, pane, inner.options.platform) && !desk.is_remote_session(id))
                .ok_or_else(not_found)
        };
        let workspace = |id: &str| snapshot.workspace(id).filter(|w| self.scope.allows_workspace(w)).ok_or_else(not_found);
        // MC-553: every top-level pane gets a bot name. Only a shared workspace grants settings, never a bot from the bot home.
        let allows_settings = |pane: &RunSession| self.scope.changes_settings() && workspace(pane.workspace_id()).is_ok();
        if method == "POST" {
            let responds = matches!(
                route.as_slice(),
                ["m1", "sessions", _, "permission" | "answers" | "plan"] | ["m1", "bot-approvals", _, "approve" | "skip"]
            );
            if !(if responds { self.scope.respond } else { self.scope.execute }) {
                return Err(denied());
            }
        } else if method != "GET" || !input.is_empty() {
            return Err(MobileError::Invalid);
        }

        let mut include_settings = false;
        match (method, route.as_slice()) {
            ("GET", ["m1", "info"]) => {
                let mut capabilities: Vec<_> =
                    ["bots", "loops", "loopControl", "loopProposals", "loopImprove"].into_iter().filter(|c| has(c)).collect();
                if desk.web_flow() {
                    capabilities.extend(["flow", "flowTimeline"]);
                }
                return Ok(value_reply(
                    200,
                    &json!({
                        "protocol":1, "web":1, "hostId":desk.host_id(), "hostName":desk.host_name(),
                        "platform":inner.options.platform, "appVersion":desk.app_version(),
                        "capabilities":capabilities, "agents":self.agents(),
                        "access":{"read":true, "execute":self.scope.execute, "respond":self.scope.respond, "settings":self.scope.changes_settings()}
                    }),
                ));
            }
            ("GET", ["m1", "state"]) => self.router.changed(),
            ("GET", ["m1", "sessions", id] | ["m1", "sessions", id, "entries"]) => {
                include_settings = allows_settings(session(id)?);
            }
            ("GET", ["m1", "sessions", id, "runs", run]) => {
                session(id)?;
                let (inner, id, run) = (inner.clone(), (*id).to_owned(), (*run).to_owned());
                return blocking(move || {
                    let pane = inner.session(&id)?;
                    let row = pane.graph_runs().iter().find(|row| row.id() == run).ok_or_else(not_found)?;
                    let output =
                        row.final_output.as_deref().or_else(|| mighty_core::model::answer_entry(row.result_entries()).map(|e| e.text()));
                    Ok(value_reply(
                        200,
                        &json!({"id":row.id(),"sessionId":pane.id(),"status":row.status(),
                        "input":wire::clean(row.input(),32768),"result":output.map(|text|wire::clean(text,32768))}),
                    ))
                })
                .await;
            }
            // MC-503: the pane's Mighty diagram, projected off the async threads and held to one relay frame.
            ("GET", ["m1", "sessions", id, "mighty"]) if desk.web_flow() => {
                if session(id)?.kind() != "claude" {
                    return Err(not_found());
                }
                // Read before the projection: a pane that moves meanwhile shows a newer revision in `/m1/state`, and is read again.
                self.router.changed();
                self.router.observe();
                let revision = self.router.session_revision(id);
                let view = flow_view(path);
                let (desk, id, names) = (desk.clone(), (*id).to_owned(), self.agent_names(&snapshot));
                let project = move |skip| {
                    let mut flow = desk.web_mighty(&id, skip, view)?;
                    if let Some(runs) = flow.pointer_mut("/session/graphRuns") {
                        hide_unseen_agents(runs, &names);
                    }
                    Some(flow)
                };
                return blocking(move || flow::fit(project, revision)).await;
            }
            ("POST", ["m1", "workspaces", id, "sessions"]) => {
                workspace(id)?;
                check_fields(&input, &["kind", "provider"])?;
                if required(&input, "kind")? != "claude" || !self.agents().iter().any(|a| Some(a.as_str()) == text(&input, "provider")) {
                    return Err(MobileError::Invalid);
                }
            }
            ("POST", ["m1", "sessions", id, operation]) => {
                let pane = session(id)?;
                match *operation {
                    "submit" => check_fields(&input, &["text"])?,
                    "stop" => check_fields(&input, &[])?,
                    "settings" if allows_settings(pane) => input = settings_body(input)?,
                    "settings" => return Err(denied()),
                    "permission" | "answers" | "plan" => self.check_response(id, operation, &input)?,
                    _ => return Err(not_found()),
                }
            }
            ("GET", ["m1", "bots"]) if has("bots") => {
                let scope = self.scope.clone();
                let desk = desk.clone();
                return blocking(move || desk.web_bots(&scope).map(|v| value_reply(200, &v)).ok_or_else(not_found)).await;
            }
            (
                "POST",
                ["m1", "bots", _, "run" | "sleep" | "wake" | "enable" | "disable"] | ["m1", "bot-approvals", _, "approve" | "skip"],
            ) if has("bots") => {
                if route[2] == "_all" {
                    return Err(not_found());
                }
                session(required(&input, "paneId")?)?;
                match route[3] {
                    "run" => {
                        check_fields(&input, &["job", "paneId", "jobKey"])?;
                        required(&input, "jobKey")?;
                        required(&input, "job")?;
                    }
                    "enable" | "disable" => {
                        check_fields(&input, &["job", "paneId"])?;
                        required(&input, "job")?;
                    }
                    _ => check_fields(&input, &["paneId"])?,
                }
                let request = MobileBotRequest {
                    route: parts[1..].to_vec(),
                    body: input,
                    device: device.to_owned(),
                    allowed: Some(self.scope.workspace_ids(&snapshot)),
                };
                let value = desk.web_bot_action(self.scope.clone(), request).await?;
                self.router.changed();
                return Ok(value_reply(200, &value));
            }
            (_, ["m1", "loops", ..]) if has("loops") && (method == "GET" || has("loopControl")) => {
                return self.loop_request(device, method, &route[2..], input).await;
            }
            _ => return Err(not_found()),
        }
        let body = (method == "POST").then(|| serde_json::value::to_raw_value(&input)).transpose().map_err(|_| MobileError::Invalid)?;
        let reply = inner.route(device, &self.from, method, path, body.as_deref()).await?;
        if method == "GET" && route[1] == "sessions" && reply.status == 200 {
            let mut data: Value = serde_json::from_str(&reply.body).map_err(|_| MobileError::Changed)?;
            project_detail(&mut data, include_settings);
            hide_unseen_agents(&mut data, &self.agent_names(&snapshot));
            return Ok(value_reply(200, &data));
        }
        Ok(reply)
    }

    fn check_response(&self, id: &str, operation: &str, input: &Map<String, Value>) -> Result<(), MobileError> {
        let inner = &self.router.inner;
        let request_id = required(input, "requestId")?;
        let run = required(input, "runId")?;
        let pending = inner.pending(id).into_iter().find(|p| p.id == request_id && p.run_id == run);
        let valid = match operation {
            "permission" => {
                check_fields(input, &["requestId", "runId", "allow"])?;
                let card = inner.desk.pending_antigravity_card(id, request_id, run);
                // A request only the app can answer is the contract's 403 (앱 전용), not a request that changed.
                let app_only = pending.as_ref().is_some_and(computer_only) || card.as_ref().is_some_and(|c| !c.can_allow());
                if app_only {
                    return Err(request(403, "Answer this request in the app."));
                }
                pending.as_ref().is_some_and(|p| {
                    !p.can_answer_plan && if p.can_answer_questions { input.get("allow") == Some(&Value::Bool(false)) } else { p.can_allow }
                }) || card.is_some_and(|p| p.can_allow())
            }
            "answers" => {
                check_fields(input, &["requestId", "runId", "answers"])?;
                pending.as_ref().is_some_and(|p| p.can_answer_questions)
            }
            _ => {
                check_fields(input, &["requestId", "runId", "decision", "feedback"])?;
                if !matches!(text(input, "decision"), Some("approveConfirmEach" | "revise" | "cancel")) {
                    return Err(denied());
                }
                pending.as_ref().is_some_and(|p| p.can_answer_plan)
            }
        };
        if valid { Ok(()) } else { Err(MobileError::Changed) }
    }
}

/// MC-506: a browser's settings write is the phone's, held to the model and the permission mode and never full access: the browser
/// drives a full-access pane the desktop chose (MC-507) but never chooses it. The desktop pane keeps its view (`"keep"`): the phone's
/// write turns it to the Mighty view.
fn settings_body(mut input: Map<String, Value>) -> Result<Map<String, Value>, MobileError> {
    check_fields(&input, &["model", "permissionMode"])?;
    if input.is_empty() || input.values().any(|v| !v.is_string()) {
        return Err(MobileError::Invalid);
    }
    if text(&input, "permissionMode") == Some(FULL_ACCESS) {
        return Err(denied());
    }
    input.insert("agentViewMode".into(), json!("keep"));
    Ok(input)
}

const FULL_ACCESS: &str = "fullAccess";

/// Every `source` of kind `agent` in `value` keeps its name only when it is one of `names`: the others name a pane out of reach.
fn hide_unseen_agents(value: &mut Value, names: &HashSet<String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| hide_unseen_agents(item, names)),
        Value::Object(fields) => {
            if let Some(source) = fields.get_mut("source").and_then(Value::as_object_mut)
                && source.get("kind").and_then(Value::as_str) == Some(RequestSourceKind::Agent.name())
                && !source.get("name").and_then(Value::as_str).is_some_and(|name| names.contains(name))
            {
                source.remove("name");
            }
            fields.values_mut().for_each(|item| hide_unseen_agents(item, names));
        }
        _ => {}
    }
}

fn project_detail(data: &mut Value, settings: bool) {
    let Some(fields) = data.as_object_mut() else { return };
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "protocol"
                | "revision"
                | "session"
                | "entries"
                | "hasOlder"
                | "hasMore"
                | "permissions"
                | "queued"
                | "changes"
                | "hostOnly"
                | "composer"
        ) || (settings && k == "settings")
    });
    // MC-506: the model and the permission mode, and every mode but full access.
    if let Some(value) = fields.get_mut("settings").and_then(Value::as_object_mut) {
        value.retain(|k, _| matches!(k.as_str(), "editable" | "model" | "permissionMode" | "options"));
        // A pane in full access is the desktop's to change: the browser sees it locked.
        if value.get("permissionMode").and_then(Value::as_str) == Some(FULL_ACCESS) {
            value.insert("editable".into(), json!(false));
        }
        if let Some(options) = value.get_mut("options").and_then(Value::as_object_mut) {
            options.retain(|k, _| matches!(k.as_str(), "models" | "permissionModes"));
            if let Some(modes) = options.get_mut("permissionModes").and_then(Value::as_array_mut) {
                modes.retain(|mode| mode["id"] != FULL_ACCESS);
            }
        }
    }
    for entry in fields.get_mut("entries").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(value) = entry.as_object_mut() {
            value.retain(|k, _| matches!(k.as_str(), "id" | "kind" | "text" | "timestamp" | "source"));
        }
    }
}
